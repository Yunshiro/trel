//! Typed component builders backed by the [`crate::props`] schema.
//!
//! Each builder collects typed methods into a `description` string using the role's
//! [`DescriptionBuilder`] and exposes common node helpers (`enabled`, `action`, `child`,
//! `origin`, `source`, `build`, `try_build`). Builders implement `Into<Node>`, so they can
//! be passed directly to `Node::child` or to another builder's `.child(...)`.
//!
//! Every builder is intentionally small: token names, state flags and value constraints
//! come from [`crate::props::schema`], and `try_build` runs the same validation as
//! [`crate::props::validate_node_props`].

use crate::props::{validate_node_props, DescriptionBuilder, PropDiagnostic};
use crate::{Action, Node, Origin, Role, SortDirection};

struct BuilderCore {
    node: Node,
    desc: DescriptionBuilder,
}

impl BuilderCore {
    fn new(role: Role, id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            node: Node::new(id, role, label),
            desc: DescriptionBuilder::new(role),
        }
    }

    fn flag(mut self, name: &'static str) -> Self {
        let desc = std::mem::replace(&mut self.desc, DescriptionBuilder::new(self.node.role));
        self.desc = desc.flag(name);
        self
    }

    fn without_flag(mut self, name: &str) -> Self {
        let desc = std::mem::replace(&mut self.desc, DescriptionBuilder::new(self.node.role));
        self.desc = desc.without_flag(name);
        self
    }

    fn prop(mut self, key: &'static str, value: impl Into<String>) -> Self {
        let desc = std::mem::replace(&mut self.desc, DescriptionBuilder::new(self.node.role));
        self.desc = desc.prop(key, value);
        self
    }

    fn without_prop(mut self, key: &str) -> Self {
        let desc = std::mem::replace(&mut self.desc, DescriptionBuilder::new(self.node.role));
        self.desc = desc.without_prop(key);
        self
    }

    fn text(mut self, text: impl Into<String>) -> Self {
        let desc = std::mem::replace(&mut self.desc, DescriptionBuilder::new(self.node.role));
        self.desc = desc.text(text);
        self
    }

    fn set_click(mut self, present: bool) -> Self {
        if present {
            self.node = self.node.action(Action::Click);
        } else {
            self.node.actions.retain(|action| *action != Action::Click);
        }
        self
    }

    fn finish(mut self) -> Node {
        self.node.description = self.desc.build();
        self.node
    }

    fn try_finish(self) -> Result<Node, Vec<PropDiagnostic>> {
        let node = self.finish();
        let diagnostics = validate_node_props(&node);
        if diagnostics.is_empty() {
            Ok(node)
        } else {
            Err(diagnostics)
        }
    }
}

macro_rules! builder_common {
    ($name:ident) => {
        impl $name {
            /// Enables or disables the node (`state.enabled`).
            pub fn enabled(mut self, enabled: bool) -> Self {
                self.core.node = self.core.node.enabled(enabled);
                self
            }

            /// Convenience inverse of [`Self::enabled`].
            pub fn disabled(mut self, disabled: bool) -> Self {
                self.core.node = self.core.node.enabled(!disabled);
                self
            }

            /// Sets the transient pointer-hover semantic state (`state.hovered`).
            pub fn hovered(mut self, hovered: bool) -> Self {
                self.core.node = self.core.node.hovered(hovered);
                self
            }

            /// Sets the transient pressed semantic state (`state.pressed`).
            pub fn pressed(mut self, pressed: bool) -> Self {
                self.core.node = self.core.node.pressed(pressed);
                self
            }

            /// Sets the transient drag-source semantic state (`state.dragging`).
            pub fn dragging(mut self, dragging: bool) -> Self {
                self.core.node = self.core.node.dragging(dragging);
                self
            }

            /// Sets the transient drop-target semantic state (`state.drop_target`).
            pub fn drop_target(mut self, drop_target: bool) -> Self {
                self.core.node = self.core.node.drop_target(drop_target);
                self
            }

            /// Adds a semantic action (deduplicated by `Node::action`).
            pub fn action(mut self, action: Action) -> Self {
                self.core.node = self.core.node.action(action);
                self
            }

            /// Appends a child node or another builder (`Into<Node>`).
            pub fn child(mut self, child: impl Into<Node>) -> Self {
                self.core.node = self.core.node.child(child.into());
                self
            }

            /// Appends several children or builders.
            pub fn children(mut self, children: impl IntoIterator<Item = impl Into<Node>>) -> Self {
                for child in children {
                    self.core.node = self.core.node.child(child.into());
                }
                self
            }

            /// Sets the content origin/trust metadata.
            pub fn origin(mut self, origin: Origin) -> Self {
                self.core.node = self.core.node.origin(origin);
                self
            }

            /// Attaches a spec source pointer.
            pub fn source(mut self, pointer: impl Into<String>) -> Self {
                self.core.node = self.core.node.source(pointer);
                self
            }

            /// Replaces the label.
            pub fn label(mut self, label: impl Into<String>) -> Self {
                self.core.node.label = label.into();
                self
            }

            /// Builds the node without validating it.
            pub fn build(self) -> Node {
                self.core.finish()
            }

            /// Builds the node and validates it against the role schema.
            pub fn try_build(self) -> Result<Node, Vec<PropDiagnostic>> {
                self.core.try_finish()
            }
        }

        impl From<$name> for Node {
            fn from(builder: $name) -> Self {
                builder.build()
            }
        }
    };
}

/// Generic schema-backed builder that works for every [`Role`].
///
/// [`Role::builder`] returns this builder for all roles; dedicated builders such as
/// [`ButtonBuilder`] or [`TableBuilder`] add strongly typed methods for common
/// components. All token helpers assert that the flag/prop is declared by the role's
/// [`crate::props::ComponentSchema`], and `try_build` runs full schema validation.
pub struct ComponentBuilder {
    core: BuilderCore,
}

impl ComponentBuilder {
    pub fn new(role: Role, id: impl Into<String>, label: impl Into<String>) -> Self {
        let mut core = BuilderCore::new(role, id, label);
        if role == Role::IconButton {
            // Match IconButtonBuilder's renderer default so generic builds stay valid.
            core.node.value = Some("plus".to_string());
        }
        Self { core }
    }

    pub fn role(&self) -> Role {
        self.core.node.role
    }

    /// Adds a schema-declared bare flag.
    pub fn flag(mut self, name: &'static str) -> Self {
        self.core = self.core.flag(name);
        self
    }

    /// Sets a schema-declared `key=value` prop.
    pub fn prop(mut self, key: &'static str, value: impl Into<String>) -> Self {
        self.core = self.core.prop(key, value);
        self
    }

    /// Removes a previously added flag.
    pub fn without_flag(mut self, name: &str) -> Self {
        self.core = self.core.without_flag(name);
        self
    }

    /// Removes a previously added prop.
    pub fn without_prop(mut self, key: &str) -> Self {
        self.core = self.core.without_prop(key);
        self
    }

    /// Appends free-form description text.
    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.core = self.core.text(text);
        self
    }

    /// Sets the node `value` field.
    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.core.node.value = Some(value.into());
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.core.node = self.core.node.selected(selected);
        self
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.core.node = self.core.node.checked(checked);
        self
    }

    pub fn expanded(mut self, expanded: bool) -> Self {
        self.core.node = self.core.node.expanded(expanded);
        self
    }

    pub fn required(mut self, required: bool) -> Self {
        self.core.node = self.core.node.required(required);
        self
    }

    pub fn read_only(mut self, read_only: bool) -> Self {
        self.core.node.state.read_only = read_only;
        self
    }

    pub fn invalid(mut self, message: impl Into<String>) -> Self {
        self.core.node.state.invalid = Some(message.into());
        self
    }

    pub fn clear_invalid(mut self) -> Self {
        self.core.node.state.invalid = None;
        self
    }

    pub fn busy(mut self, busy: bool) -> Self {
        self.core.node = self.core.node.busy(busy);
        self
    }
}

builder_common!(ComponentBuilder);

impl Role {
    /// Starts a generic schema-backed builder for this role.
    pub fn builder(self, id: impl Into<String>, label: impl Into<String>) -> ComponentBuilder {
        ComponentBuilder::new(self, id, label)
    }
}

macro_rules! role_builder_base {
    ($name:ident => $role:ident) => {
        #[doc = concat!("Builder for [`Role::", stringify!($role), "`] backed by its component schema.")]
        pub struct $name {
            core: BuilderCore,
        }

        impl $name {
            pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
                Self {
                    core: BuilderCore::new(Role::$role, id, label),
                }
            }

            pub fn role(&self) -> Role {
                self.core.node.role
            }
        }

        builder_common!($name);
    };
}

macro_rules! simple_role_builder {
    ($name:ident => $role:ident) => {
        role_builder_base!($name => $role);

        impl $name {
            pub fn flag(mut self, name: &'static str) -> Self {
                self.core = self.core.flag(name);
                self
            }

            pub fn prop(mut self, key: &'static str, value: impl Into<String>) -> Self {
                self.core = self.core.prop(key, value);
                self
            }

            pub fn text(mut self, text: impl Into<String>) -> Self {
                self.core = self.core.text(text);
                self
            }

            pub fn value(mut self, value: impl Into<String>) -> Self {
                self.core.node.value = Some(value.into());
                self
            }

            pub fn selected(mut self, selected: bool) -> Self {
                self.core.node = self.core.node.selected(selected);
                self
            }

            pub fn checked(mut self, checked: bool) -> Self {
                self.core.node = self.core.node.checked(checked);
                self
            }

            pub fn expanded(mut self, expanded: bool) -> Self {
                self.core.node = self.core.node.expanded(expanded);
                self
            }

            pub fn required(mut self, required: bool) -> Self {
                self.core.node = self.core.node.required(required);
                self
            }

            pub fn read_only(mut self, read_only: bool) -> Self {
                self.core.node.state.read_only = read_only;
                self
            }

            pub fn invalid(mut self, message: impl Into<String>) -> Self {
                self.core.node.state.invalid = Some(message.into());
                self
            }

            pub fn clear_invalid(mut self) -> Self {
                self.core.node.state.invalid = None;
                self
            }

            pub fn busy(mut self, busy: bool) -> Self {
                self.core.node = self.core.node.busy(busy);
                self
            }
        }
    };
}

/// Alignment token shared by [`StackBuilder`], [`PositionedBuilder`] and layout CSS.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Alignment {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Center,
    Top,
    Bottom,
    Left,
    Right,
    Stretch,
}

impl Alignment {
    pub const ALL: [Alignment; 10] = [
        Alignment::TopLeft,
        Alignment::TopRight,
        Alignment::BottomLeft,
        Alignment::BottomRight,
        Alignment::Center,
        Alignment::Top,
        Alignment::Bottom,
        Alignment::Left,
        Alignment::Right,
        Alignment::Stretch,
    ];

    /// Description token spelling.
    pub fn as_token(self) -> &'static str {
        match self {
            Alignment::TopLeft => "top-left",
            Alignment::TopRight => "top-right",
            Alignment::BottomLeft => "bottom-left",
            Alignment::BottomRight => "bottom-right",
            Alignment::Center => "center",
            Alignment::Top => "top",
            Alignment::Bottom => "bottom",
            Alignment::Left => "left",
            Alignment::Right => "right",
            Alignment::Stretch => "stretch",
        }
    }

    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|alignment| alignment.as_token() == token)
    }
}

/// Side a table column is pinned to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PinSide {
    Left,
    Right,
}

impl PinSide {
    pub fn as_str(self) -> &'static str {
        match self {
            PinSide::Left => "left",
            PinSide::Right => "right",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "left" => Some(PinSide::Left),
            "right" => Some(PinSide::Right),
            _ => None,
        }
    }
}

/// Builder for [`Role::Button`].
///
/// Primary/secondary emphasis is derived by the renderer from the node id (ending in
/// `/primary` or `/new`) or the label (starting with Save/Create/New), so there is no
/// emphasis token; `small` is the only description flag.
pub struct ButtonBuilder {
    core: BuilderCore,
}

impl ButtonBuilder {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            core: BuilderCore::new(Role::Button, id, label),
        }
    }

    /// Compact button height (description flag `small`).
    pub fn small(mut self) -> Self {
        self.core = self.core.flag("small");
        self
    }

    /// Shows an inline spinner and `aria-busy` while busy.
    pub fn busy(mut self, busy: bool) -> Self {
        self.core.node = self.core.node.busy(busy);
        self
    }

    /// Adds the `click` action.
    pub fn on_click(mut self) -> Self {
        self.core.node = self.core.node.action(Action::Click);
        self
    }
}

builder_common!(ButtonBuilder);

/// Builder for [`Role::IconButton`].
///
/// `value` is the icon name and defaults to `plus` (matching the renderer fallback).
pub struct IconButtonBuilder {
    core: BuilderCore,
}

impl IconButtonBuilder {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        let mut core = BuilderCore::new(Role::IconButton, id, label);
        core.node.value = Some("plus".to_string());
        Self { core }
    }

    /// Sets the icon name from the built-in icon set.
    pub fn icon(mut self, icon: impl Into<String>) -> Self {
        self.core.node.value = Some(icon.into());
        self
    }

    /// Primary emphasis (clears `ghost`).
    pub fn primary(mut self) -> Self {
        self.core = self.core.flag("primary").without_flag("ghost");
        self
    }

    /// Ghost emphasis (clears `primary`).
    pub fn ghost(mut self) -> Self {
        self.core = self.core.flag("ghost").without_flag("primary");
        self
    }

    /// Small icon button (clears `lg`).
    pub fn small(mut self) -> Self {
        self.core = self.core.flag("sm").without_flag("lg");
        self
    }

    /// Large icon button (clears `sm`).
    pub fn large(mut self) -> Self {
        self.core = self.core.flag("lg").without_flag("sm");
        self
    }

    /// Shows a spinner and `aria-busy` while busy.
    pub fn busy(mut self, busy: bool) -> Self {
        self.core.node = self.core.node.busy(busy);
        self
    }

    /// Adds a Tooltip child labelled `text`, wiring `aria-describedby` in the renderer.
    pub fn tooltip(mut self, text: impl Into<String>) -> Self {
        let tooltip_id = format!("{}/tooltip", self.core.node.id);
        self.core.node = self
            .core
            .node
            .child(Node::new(tooltip_id, Role::Tooltip, text));
        self
    }

    /// Adds the `click` action.
    pub fn on_click(mut self) -> Self {
        self.core.node = self.core.node.action(Action::Click);
        self
    }
}

builder_common!(IconButtonBuilder);

/// Builder for [`Role::TextInput`].
pub struct TextInputBuilder {
    core: BuilderCore,
}

impl TextInputBuilder {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            core: BuilderCore::new(Role::TextInput, id, label),
        }
    }

    /// Current input text.
    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.core.node.value = Some(value.into());
        self
    }

    /// Free-form hint text (also used as the placeholder).
    pub fn hint(mut self, text: impl Into<String>) -> Self {
        self.core = self.core.text(text);
        self
    }

    /// Alias of [`Self::hint`] (the renderer uses the hint as placeholder).
    pub fn placeholder(self, text: impl Into<String>) -> Self {
        self.hint(text)
    }

    /// Render as a password input.
    pub fn password(mut self) -> Self {
        self.core = self.core.flag("password");
        self
    }

    /// Show a clear button.
    pub fn clear(mut self) -> Self {
        self.core = self.core.flag("clear");
        self
    }

    /// Use the monospace input style.
    pub fn mono(mut self) -> Self {
        self.core = self.core.flag("mono");
        self
    }

    /// Show a character counter.
    pub fn counter(mut self) -> Self {
        self.core = self.core.flag("counter");
        self
    }

    /// Maximum character length (`maxlength`), clamped to 1..=1,000,000.
    pub fn max_length(mut self, max: u32) -> Self {
        let max = max.clamp(1, 1_000_000);
        self.core = self.core.prop("maxlength", max.to_string());
        self
    }

    /// Affix text before the input (empty text clears the prefix).
    pub fn prefix(mut self, text: impl Into<String>) -> Self {
        let text = text.into();
        self.core = if text.is_empty() {
            self.core.without_prop("prefix")
        } else {
            self.core.prop("prefix", text)
        };
        self
    }

    /// Affix text after the input (empty text clears the suffix).
    pub fn suffix(mut self, text: impl Into<String>) -> Self {
        let text = text.into();
        self.core = if text.is_empty() {
            self.core.without_prop("suffix")
        } else {
            self.core.prop("suffix", text)
        };
        self
    }

    /// Marks the input as required.
    pub fn required(mut self, required: bool) -> Self {
        self.core.node = self.core.node.required(required);
        self
    }

    /// Marks the input as read-only.
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.core.node.state.read_only = read_only;
        self
    }

    /// Sets the validation error message (`state.invalid`).
    pub fn invalid(mut self, message: impl Into<String>) -> Self {
        self.core.node.state.invalid = Some(message.into());
        self
    }

    /// Clears the validation error message.
    pub fn clear_invalid(mut self) -> Self {
        self.core.node.state.invalid = None;
        self
    }

    /// Adds the `set-text` interaction action.
    pub fn on_change(mut self) -> Self {
        self.core.node = self.core.node.action(Action::SetText);
        self
    }
}

builder_common!(TextInputBuilder);

/// Builder for [`Role::Textarea`].
pub struct TextareaBuilder {
    core: BuilderCore,
}

impl TextareaBuilder {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            core: BuilderCore::new(Role::Textarea, id, label),
        }
    }

    /// Current textarea content.
    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.core.node.value = Some(value.into());
        self
    }

    /// Free-form hint text (also used as placeholder).
    pub fn hint(mut self, text: impl Into<String>) -> Self {
        self.core = self.core.text(text);
        self
    }

    /// Alias of [`Self::hint`].
    pub fn placeholder(self, text: impl Into<String>) -> Self {
        self.hint(text)
    }

    /// Marks the textarea as required.
    pub fn required(mut self, required: bool) -> Self {
        self.core.node = self.core.node.required(required);
        self
    }

    /// Marks the textarea as read-only.
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.core.node.state.read_only = read_only;
        self
    }

    /// Sets the validation error message (`state.invalid`).
    pub fn invalid(mut self, message: impl Into<String>) -> Self {
        self.core.node.state.invalid = Some(message.into());
        self
    }

    /// Clears the validation error message.
    pub fn clear_invalid(mut self) -> Self {
        self.core.node.state.invalid = None;
        self
    }

    /// Adds the `set-text` interaction action.
    pub fn on_change(mut self) -> Self {
        self.core.node = self.core.node.action(Action::SetText);
        self
    }
}

builder_common!(TextareaBuilder);

/// Builder for [`Role::Checkbox`].
pub struct CheckboxBuilder {
    core: BuilderCore,
}

impl CheckboxBuilder {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            core: BuilderCore::new(Role::Checkbox, id, label),
        }
    }

    /// Sets the checked state (`Some(true)` or `Some(false)`).
    pub fn checked(mut self, checked: bool) -> Self {
        self.core.node = self.core.node.checked(checked);
        self
    }

    /// Supporting copy rendered beside the checkbox.
    pub fn copy(mut self, text: impl Into<String>) -> Self {
        self.core = self.core.text(text);
        self
    }

    /// Marks the checkbox as required.
    pub fn required(mut self, required: bool) -> Self {
        self.core.node = self.core.node.required(required);
        self
    }

    /// Sets the validation error message (`state.invalid`).
    pub fn invalid(mut self, message: impl Into<String>) -> Self {
        self.core.node.state.invalid = Some(message.into());
        self
    }

    /// Adds the `click` action.
    pub fn on_click(mut self) -> Self {
        self.core.node = self.core.node.action(Action::Click);
        self
    }
}

builder_common!(CheckboxBuilder);

/// Builder for [`Role::Radio`].
pub struct RadioBuilder {
    core: BuilderCore,
}

impl RadioBuilder {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            core: BuilderCore::new(Role::Radio, id, label),
        }
    }

    /// Sets the checked state (`Some(true)` or `Some(false)`).
    pub fn checked(mut self, checked: bool) -> Self {
        self.core.node = self.core.node.checked(checked);
        self
    }

    /// Supporting copy rendered beside the radio.
    pub fn copy(mut self, text: impl Into<String>) -> Self {
        self.core = self.core.text(text);
        self
    }

    /// Marks the radio as required.
    pub fn required(mut self, required: bool) -> Self {
        self.core.node = self.core.node.required(required);
        self
    }

    /// Sets the validation error message (`state.invalid`).
    pub fn invalid(mut self, message: impl Into<String>) -> Self {
        self.core.node.state.invalid = Some(message.into());
        self
    }

    /// Adds the `click` action.
    pub fn on_click(mut self) -> Self {
        self.core.node = self.core.node.action(Action::Click);
        self
    }
}

builder_common!(RadioBuilder);

/// Builder for [`Role::Switch`].
pub struct SwitchBuilder {
    core: BuilderCore,
}

impl SwitchBuilder {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            core: BuilderCore::new(Role::Switch, id, label),
        }
    }

    /// Sets the checked state (`Some(true)` or `Some(false)`).
    pub fn checked(mut self, checked: bool) -> Self {
        self.core.node = self.core.node.checked(checked);
        self
    }

    /// Supporting copy rendered beside the switch.
    pub fn copy(mut self, text: impl Into<String>) -> Self {
        self.core = self.core.text(text);
        self
    }

    /// Marks the switch as required.
    pub fn required(mut self, required: bool) -> Self {
        self.core.node = self.core.node.required(required);
        self
    }

    /// Sets the validation error message (`state.invalid`).
    pub fn invalid(mut self, message: impl Into<String>) -> Self {
        self.core.node.state.invalid = Some(message.into());
        self
    }

    /// Adds the `click` action.
    pub fn on_click(mut self) -> Self {
        self.core.node = self.core.node.action(Action::Click);
        self
    }
}

builder_common!(SwitchBuilder);

/// Builder for [`Role::Combobox`].
pub struct ComboboxBuilder {
    core: BuilderCore,
}

impl ComboboxBuilder {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            core: BuilderCore::new(Role::Combobox, id, label),
        }
    }

    /// Selected option text (or badge text in a table cell).
    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.core.node.value = Some(value.into());
        self
    }

    /// Sets the option list as `Options: a, b, c` (the renderer's option metadata format).
    pub fn options<I, S>(mut self, options: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let options: Vec<String> = options.into_iter().map(Into::into).collect();
        self.core = self.core.text(format!("Options: {}", options.join(", ")));
        self
    }

    /// Free-form description/options metadata text.
    pub fn hint(mut self, text: impl Into<String>) -> Self {
        self.core = self.core.text(text);
        self
    }

    /// Marks the control as required.
    pub fn required(mut self, required: bool) -> Self {
        self.core.node = self.core.node.required(required);
        self
    }

    /// Marks the control as read-only.
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.core.node.state.read_only = read_only;
        self
    }

    /// Sets the validation error message (`state.invalid`).
    pub fn invalid(mut self, message: impl Into<String>) -> Self {
        self.core.node.state.invalid = Some(message.into());
        self
    }

    /// Clears the validation error message.
    pub fn clear_invalid(mut self) -> Self {
        self.core.node.state.invalid = None;
        self
    }

    /// Adds the `set-value` action used for option changes.
    pub fn on_select(mut self) -> Self {
        self.core.node = self.core.node.action(Action::SetValue);
        self
    }

    /// Adds the `click` action.
    pub fn on_click(mut self) -> Self {
        self.core.node = self.core.node.action(Action::Click);
        self
    }
}

builder_common!(ComboboxBuilder);

/// Builder for [`Role::Table`].
pub struct TableBuilder {
    core: BuilderCore,
}

impl TableBuilder {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            core: BuilderCore::new(Role::Table, id, label),
        }
    }

    /// Sticky header style.
    pub fn sticky(mut self) -> Self {
        self.core = self.core.flag("sticky");
        self
    }

    /// Virtualized row style.
    pub fn virtualized(mut self) -> Self {
        self.core = self.core.flag("virtual");
        self
    }

    /// Compact row density.
    pub fn dense(mut self) -> Self {
        self.core = self.core.flag("dense");
        self
    }

    /// Alternating row striping.
    pub fn striped(mut self) -> Self {
        self.core = self.core.flag("striped");
        self
    }

    /// 1-based page number for row slicing (applied only with a `page-size`).
    pub fn page(mut self, page: u32) -> Self {
        let page = page.clamp(1, 1_000_000);
        self.core = self.core.prop("page", page.to_string());
        self
    }

    /// Rows per page (clamped to 1..=500); enables pagination slicing.
    pub fn page_size(mut self, size: u32) -> Self {
        let size = size.clamp(1, 500);
        self.core = self.core.prop("page-size", size.to_string());
        self
    }

    /// Sets both page number and page size.
    pub fn page_slice(self, page: u32, size: u32) -> Self {
        self.page(page).page_size(size)
    }

    /// Appends a column header builder (or any `Into<Node>` column header).
    pub fn column(mut self, header: impl Into<Node>) -> Self {
        self.core.node = self.core.node.child(header.into());
        self
    }

    /// Appends a table row builder (or any `Into<Node>` row).
    pub fn row(mut self, row: impl Into<Node>) -> Self {
        self.core.node = self.core.node.child(row.into());
        self
    }

    /// Appends a Status child used as the empty-state message.
    pub fn empty(mut self, message: impl Into<String>) -> Self {
        let id = format!("{}/empty", self.core.node.id);
        self.core.node = self.core.node.child(Node::new(id, Role::Status, message));
        self
    }
}

builder_common!(TableBuilder);

/// Builder for [`Role::ColumnHeader`].
pub struct ColumnHeaderBuilder {
    core: BuilderCore,
}

impl ColumnHeaderBuilder {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            core: BuilderCore::new(Role::ColumnHeader, id, label),
        }
    }

    /// Column width in pixels, clamped to 32..=960.
    pub fn width(mut self, width: u32) -> Self {
        let width = width.clamp(32, 960);
        self.core = self.core.prop("w", width.to_string());
        self
    }

    /// Pins the column to the given side.
    pub fn pin(mut self, side: PinSide) -> Self {
        self.core = self.core.prop("pin", side.as_str());
        self
    }

    /// Pins the column to the left.
    pub fn pin_left(self) -> Self {
        self.pin(PinSide::Left)
    }

    /// Pins the column to the right.
    pub fn pin_right(self) -> Self {
        self.pin(PinSide::Right)
    }

    /// Hides the column.
    pub fn hidden(mut self) -> Self {
        self.core = self.core.flag("hidden");
        self
    }

    /// Makes the header clickable/sortable (`Action::Click`).
    pub fn sortable(mut self, sortable: bool) -> Self {
        self.core = self.core.set_click(sortable);
        self
    }

    /// Sets the sort direction value and marks the header sortable.
    pub fn sort_direction(self, direction: SortDirection) -> Self {
        let mut this = self.sortable(true);
        this.core.node.value = Some(direction.as_str().to_string());
        this
    }

    /// Raw value (for example `asc`/`desc`).
    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.core.node.value = Some(value.into());
        self
    }
}

builder_common!(ColumnHeaderBuilder);

/// Builder for [`Role::Row`], used for table rows and horizontal layout rows.
pub struct RowBuilder {
    core: BuilderCore,
}

impl RowBuilder {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            core: BuilderCore::new(Role::Row, id, label),
        }
    }

    /// Marks a table row as selected.
    pub fn selected(mut self, selected: bool) -> Self {
        self.core.node = self.core.node.selected(selected);
        self
    }

    /// Expands or collapses a table row (shows its detail row when true).
    pub fn expanded(mut self, expanded: bool) -> Self {
        self.core.node = self.core.node.expanded(expanded);
        self
    }

    /// Tree indentation depth, clamped to 0..=256.
    pub fn depth(mut self, depth: u32) -> Self {
        let depth = depth.clamp(0, 256);
        self.core = self.core.prop("depth", depth.to_string());
        self
    }

    /// Appends a cell builder or any `Into<Node>` child.
    pub fn cell(mut self, cell: impl Into<Node>) -> Self {
        self.core.node = self.core.node.child(cell.into());
        self
    }

    /// Adds the `select` action used for row selection.
    pub fn on_select(mut self) -> Self {
        self.core.node = self.core.node.action(Action::Select);
        self
    }

    /// Adds the `click` action.
    pub fn on_click(mut self) -> Self {
        self.core.node = self.core.node.action(Action::Click);
        self
    }
}

builder_common!(RowBuilder);

/// Builder for [`Role::Cell`].
pub struct CellBuilder {
    core: BuilderCore,
}

impl CellBuilder {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            core: BuilderCore::new(Role::Cell, id, label),
        }
    }

    /// Cell text.
    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.core.node.value = Some(value.into());
        self
    }

    /// Enables inline text editing (`Action::SetText`).
    pub fn editable(mut self, editable: bool) -> Self {
        if editable {
            self.core.node = self.core.node.action(Action::SetText);
        } else {
            self.core
                .node
                .actions
                .retain(|action| *action != Action::SetText);
        }
        self
    }

    /// Adds `set-text` (inline text edit action).
    pub fn on_text_edit(mut self) -> Self {
        self.core.node = self.core.node.action(Action::SetText);
        self
    }

    /// Adds `set-value` (inline value edit action).
    pub fn on_value_edit(mut self) -> Self {
        self.core.node = self.core.node.action(Action::SetValue);
        self
    }
}

builder_common!(CellBuilder);

/// Builder for [`Role::Dialog`].
pub struct DialogBuilder {
    core: BuilderCore,
}

impl DialogBuilder {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            core: BuilderCore::new(Role::Dialog, id, label),
        }
    }

    /// Appends a field or arbitrary child node.
    pub fn field(mut self, child: impl Into<Node>) -> Self {
        self.core.node = self.core.node.child(child.into());
        self
    }

    /// Appends a text input field.
    pub fn text_input(self, field: TextInputBuilder) -> Self {
        self.field(field)
    }

    /// Appends a textarea field.
    pub fn textarea(self, field: TextareaBuilder) -> Self {
        self.field(field)
    }

    /// Appends a combobox field.
    pub fn combobox(self, field: ComboboxBuilder) -> Self {
        self.field(field)
    }

    /// Appends a checkbox field.
    pub fn checkbox(self, field: CheckboxBuilder) -> Self {
        self.field(field)
    }

    /// Appends a switch field.
    pub fn switch(self, field: SwitchBuilder) -> Self {
        self.field(field)
    }

    /// Appends a secondary action button with the click action.
    pub fn secondary_button(mut self, id: impl Into<String>, label: impl Into<String>) -> Self {
        let button = ButtonBuilder::new(id, label).on_click().build();
        self.core.node = self.core.node.child(button);
        self
    }

    /// Appends a primary action button with the click action.
    ///
    /// Use an id ending in `/primary` or `/new`, or a label starting with Save/Create/New,
    /// so the renderer orders and styles it as the primary action.
    pub fn primary_button(mut self, id: impl Into<String>, label: impl Into<String>) -> Self {
        let button = ButtonBuilder::new(id, label).on_click().build();
        self.core.node = self.core.node.child(button);
        self
    }

    /// Appends a Cancel button with id `<dialog-id>/cancel`.
    pub fn cancel_button(mut self, label: impl Into<String>) -> Self {
        let id = format!("{}/cancel", self.core.node.id);
        let button = ButtonBuilder::new(id, label).on_click().build();
        self.core.node = self.core.node.child(button);
        self
    }

    /// Appends a Save button with id `<dialog-id>/primary` (auto primary styling) and click action.
    pub fn save_button(mut self, label: impl Into<String>) -> Self {
        let id = format!("{}/primary", self.core.node.id);
        let button = ButtonBuilder::new(id, label).on_click().build();
        self.core.node = self.core.node.child(button);
        self
    }
}

builder_common!(DialogBuilder);

/// Builder for [`Role::Toast`].
pub struct ToastBuilder {
    core: BuilderCore,
}

impl ToastBuilder {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            core: BuilderCore::new(Role::Toast, id, label),
        }
    }

    /// Makes the toast clickable-to-dismiss (`Action::Click`).
    pub fn dismissible(mut self) -> Self {
        self.core.node = self.core.node.action(Action::Click);
        self
    }

    /// Appends an action button child (for example Undo) with the click action.
    pub fn action_button(mut self, id: impl Into<String>, label: impl Into<String>) -> Self {
        let button = ButtonBuilder::new(id, label).on_click().build();
        self.core.node = self.core.node.child(button);
        self
    }
}

builder_common!(ToastBuilder);

/// Builder for [`Role::Badge`].
pub struct BadgeBuilder {
    core: BuilderCore,
}

impl BadgeBuilder {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            core: BuilderCore::new(Role::Badge, id, label),
        }
    }

    /// Marker text/count.
    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.core.node.value = Some(value.into());
        self
    }

    /// Dot-only marker.
    pub fn dot(mut self) -> Self {
        self.core = self.core.flag("dot");
        self
    }

    /// Accent tone.
    pub fn accent(mut self) -> Self {
        self.core = self.core.flag("accent");
        self
    }

    /// Muted tone.
    pub fn muted(mut self) -> Self {
        self.core = self.core.flag("muted");
        self
    }
}

builder_common!(BadgeBuilder);

/// Builder for [`Role::Stack`].
pub struct StackBuilder {
    core: BuilderCore,
}

impl StackBuilder {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            core: BuilderCore::new(Role::Stack, id, label),
        }
    }

    /// Sets the alignment token (replaces any previous alignment token).
    pub fn align(mut self, alignment: Alignment) -> Self {
        for candidate in Alignment::ALL {
            self.core = self.core.without_flag(candidate.as_token());
        }
        self.core = self.core.flag(alignment.as_token());
        self
    }

    /// Aligns children to the center (`center` token).
    pub fn center(self) -> Self {
        self.align(Alignment::Center)
    }
}

builder_common!(StackBuilder);

/// Builder for [`Role::Positioned`].
pub struct PositionedBuilder {
    core: BuilderCore,
}

impl PositionedBuilder {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            core: BuilderCore::new(Role::Positioned, id, label),
        }
    }

    /// Sets the alignment token (replaces any previous alignment token).
    pub fn align(mut self, alignment: Alignment) -> Self {
        for candidate in Alignment::ALL {
            self.core = self.core.without_flag(candidate.as_token());
        }
        self.core = self.core.flag(alignment.as_token());
        self
    }
}

builder_common!(PositionedBuilder);

/// Builder for [`Role::Grid`].
pub struct GridBuilder {
    core: BuilderCore,
}

impl GridBuilder {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            core: BuilderCore::new(Role::Grid, id, label),
        }
    }

    /// Column count, clamped to 1..=12.
    pub fn cols(mut self, cols: u32) -> Self {
        let cols = cols.clamp(1, 12);
        self.core = self.core.prop("cols", cols.to_string());
        self
    }

    /// Gap in pixels, clamped to 0..=96.
    pub fn gap(mut self, gap: u32) -> Self {
        let gap = gap.clamp(0, 96);
        self.core = self.core.prop("gap", gap.to_string());
        self
    }

    /// Fallback column count used when `cols` is absent (stored in `value`).
    pub fn fallback_cols(mut self, cols: u32) -> Self {
        self.core.node.value = Some(cols.clamp(1, 12).to_string());
        self
    }
}

builder_common!(GridBuilder);

/// Builder for [`Role::Wrap`].
pub struct WrapBuilder {
    core: BuilderCore,
}

impl WrapBuilder {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            core: BuilderCore::new(Role::Wrap, id, label),
        }
    }

    /// Gap in pixels, clamped to 0..=96.
    pub fn gap(mut self, gap: u32) -> Self {
        let gap = gap.clamp(0, 96);
        self.core = self.core.prop("gap", gap.to_string());
        self
    }

    fn alignment_flag(mut self, name: &'static str) -> Self {
        for candidate in ["start", "center", "end"] {
            self.core = self.core.without_flag(candidate);
        }
        self.core = self.core.flag(name);
        self
    }

    /// Aligns items to the start of the cross axis.
    pub fn start(self) -> Self {
        self.alignment_flag("start")
    }

    /// Centers items on the cross axis.
    pub fn center(self) -> Self {
        self.alignment_flag("center")
    }

    /// Aligns items to the end of the cross axis.
    pub fn end(self) -> Self {
        self.alignment_flag("end")
    }
}

builder_common!(WrapBuilder);

/// Builder for [`Role::Padding`].
pub struct PaddingBuilder {
    core: BuilderCore,
}

impl PaddingBuilder {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            core: BuilderCore::new(Role::Padding, id, label),
        }
    }

    fn padding_prop(mut self, key: &'static str, value: u32) -> Self {
        self.core = self.core.prop(key, value.clamp(0, 256).to_string());
        self
    }

    /// Base padding for all sides (`p`).
    pub fn all(self, value: u32) -> Self {
        self.padding_prop("p", value)
    }

    /// Horizontal padding (`px`).
    pub fn x(self, value: u32) -> Self {
        self.padding_prop("px", value)
    }

    /// Vertical padding (`py`).
    pub fn y(self, value: u32) -> Self {
        self.padding_prop("py", value)
    }

    /// Top padding (`pt`).
    pub fn top(self, value: u32) -> Self {
        self.padding_prop("pt", value)
    }

    /// Right padding (`pr`).
    pub fn right(self, value: u32) -> Self {
        self.padding_prop("pr", value)
    }

    /// Bottom padding (`pb`).
    pub fn bottom(self, value: u32) -> Self {
        self.padding_prop("pb", value)
    }

    /// Left padding (`pl`).
    pub fn left(self, value: u32) -> Self {
        self.padding_prop("pl", value)
    }

    /// Fallback base padding stored in `value` (used when `p` is absent).
    pub fn fallback(mut self, value: u32) -> Self {
        self.core.node.value = Some(value.clamp(0, 256).to_string());
        self
    }
}

builder_common!(PaddingBuilder);

// ---------------------------------------------------------------------------
// Dedicated builders for the remaining roles.
// ---------------------------------------------------------------------------

simple_role_builder!(WindowBuilder => Window);
simple_role_builder!(ScreenBuilder => Screen);
simple_role_builder!(ToolbarBuilder => Toolbar);
simple_role_builder!(HeadingBuilder => Heading);
simple_role_builder!(TextBuilder => Text);
simple_role_builder!(ScrollbarBuilder => Scrollbar);
impl ScrollbarBuilder {
    pub fn horizontal(mut self) -> Self {
        self.core = self.core.flag("horizontal");
        self
    }
}
simple_role_builder!(StatusBuilder => Status);
simple_role_builder!(EmptyBuilder => Empty);
simple_role_builder!(TabListBuilder => TabList);
simple_role_builder!(TabBuilder => Tab);
simple_role_builder!(SeparatorBuilder => Separator);
impl SeparatorBuilder {
    pub fn vertical(mut self) -> Self {
        self.core = self.core.flag("vertical");
        self
    }
}
simple_role_builder!(SpacerBuilder => Spacer);
simple_role_builder!(SegmentedButtonBuilder => SegmentedButton);
simple_role_builder!(BottomSheetBuilder => BottomSheet);
simple_role_builder!(LoadingOverlayBuilder => LoadingOverlay);
simple_role_builder!(ConfirmDialogBuilder => ConfirmDialog);
simple_role_builder!(FormBuilder => Form);
simple_role_builder!(FormFieldBuilder => FormField);
simple_role_builder!(ExpansionTileBuilder => ExpansionTile);
simple_role_builder!(BreadcrumbBuilder => Breadcrumb);
simple_role_builder!(TreeViewBuilder => TreeView);
simple_role_builder!(StepperBuilder => Stepper);
simple_role_builder!(UploadBuilder => Upload);
simple_role_builder!(TimelineBuilder => Timeline);
simple_role_builder!(CarouselBuilder => Carousel);
simple_role_builder!(StatisticBuilder => Statistic);
simple_role_builder!(ChartBuilder => Chart);
simple_role_builder!(HeatmapBuilder => Heatmap);
simple_role_builder!(TabPanelBuilder => TabPanel);
simple_role_builder!(PopoverBuilder => Popover);
simple_role_builder!(HoverCardBuilder => HoverCard);
simple_role_builder!(CommandPaletteBuilder => CommandPalette);
simple_role_builder!(ContextMenuBuilder => ContextMenu);
simple_role_builder!(RefreshIndicatorBuilder => RefreshIndicator);
simple_role_builder!(AppBarBuilder => AppBar);
simple_role_builder!(NavigationBarBuilder => NavigationBar);
simple_role_builder!(NavigationRailBuilder => NavigationRail);
simple_role_builder!(NavigationDrawerBuilder => NavigationDrawer);
simple_role_builder!(ScaffoldBuilder => Scaffold);
simple_role_builder!(MapBuilder => Map);
simple_role_builder!(WebViewBuilder => WebView);
simple_role_builder!(VideoBuilder => Video);
simple_role_builder!(CanvasBuilder => Canvas);

role_builder_base!(SliderBuilder => Slider);
impl SliderBuilder {
    pub fn value(mut self, value: impl ToString) -> Self {
        self.core.node.value = Some(value.to_string());
        self
    }

    pub fn min(mut self, min: f64) -> Self {
        self.core = self.core.prop("min", min.clamp(-1.0e9, 1.0e9).to_string());
        self
    }

    pub fn max(mut self, max: f64) -> Self {
        self.core = self.core.prop("max", max.clamp(-1.0e9, 1.0e9).to_string());
        self
    }

    pub fn step(mut self, step: f64) -> Self {
        self.core = self
            .core
            .prop("step", step.clamp(0.000_001, 1.0e9).to_string());
        self
    }

    pub fn suffix(mut self, suffix: impl Into<String>) -> Self {
        let suffix = suffix.into();
        self.core = if suffix.is_empty() {
            self.core.without_prop("suffix")
        } else {
            self.core.prop("suffix", suffix)
        };
        self
    }

    pub fn required(mut self, required: bool) -> Self {
        self.core.node = self.core.node.required(required);
        self
    }

    pub fn invalid(mut self, message: impl Into<String>) -> Self {
        self.core.node.state.invalid = Some(message.into());
        self
    }

    pub fn clear_invalid(mut self) -> Self {
        self.core.node.state.invalid = None;
        self
    }

    pub fn on_change(mut self) -> Self {
        self.core.node = self.core.node.action(Action::SetValue);
        self
    }
}

role_builder_base!(NumberInputBuilder => NumberInput);
impl NumberInputBuilder {
    pub fn value(mut self, value: impl ToString) -> Self {
        self.core.node.value = Some(value.to_string());
        self
    }

    pub fn min(mut self, min: f64) -> Self {
        self.core = self.core.prop("min", min.clamp(-1.0e9, 1.0e9).to_string());
        self
    }

    pub fn max(mut self, max: f64) -> Self {
        self.core = self.core.prop("max", max.clamp(-1.0e9, 1.0e9).to_string());
        self
    }

    pub fn step(mut self, step: f64) -> Self {
        self.core = self
            .core
            .prop("step", step.clamp(0.000_001, 1.0e9).to_string());
        self
    }

    pub fn prefix(mut self, prefix: impl Into<String>) -> Self {
        let prefix = prefix.into();
        self.core = if prefix.is_empty() {
            self.core.without_prop("prefix")
        } else {
            self.core.prop("prefix", prefix)
        };
        self
    }

    pub fn suffix(mut self, suffix: impl Into<String>) -> Self {
        let suffix = suffix.into();
        self.core = if suffix.is_empty() {
            self.core.without_prop("suffix")
        } else {
            self.core.prop("suffix", suffix)
        };
        self
    }

    pub fn required(mut self, required: bool) -> Self {
        self.core.node = self.core.node.required(required);
        self
    }

    pub fn read_only(mut self, read_only: bool) -> Self {
        self.core.node.state.read_only = read_only;
        self
    }

    pub fn invalid(mut self, message: impl Into<String>) -> Self {
        self.core.node.state.invalid = Some(message.into());
        self
    }

    pub fn clear_invalid(mut self) -> Self {
        self.core.node.state.invalid = None;
        self
    }

    pub fn on_change(mut self) -> Self {
        self.core.node = self.core.node.action(Action::SetValue);
        self
    }
}

role_builder_base!(SearchBuilder => Search);
impl SearchBuilder {
    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.core.node.value = Some(value.into());
        self
    }

    pub fn hint(mut self, text: impl Into<String>) -> Self {
        self.core = self.core.text(text);
        self
    }

    pub fn placeholder(self, text: impl Into<String>) -> Self {
        self.hint(text)
    }

    pub fn required(mut self, required: bool) -> Self {
        self.core.node = self.core.node.required(required);
        self
    }

    pub fn invalid(mut self, message: impl Into<String>) -> Self {
        self.core.node.state.invalid = Some(message.into());
        self
    }

    pub fn clear_invalid(mut self) -> Self {
        self.core.node.state.invalid = None;
        self
    }

    pub fn on_change(mut self) -> Self {
        self.core.node = self.core.node.action(Action::SetText);
        self
    }
}

role_builder_base!(DatePickerBuilder => DatePicker);
impl DatePickerBuilder {
    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.core.node.value = Some(value.into());
        self
    }

    pub fn month(mut self, month: impl Into<String>) -> Self {
        self.core = self.core.prop("month", month);
        self
    }

    pub fn required(mut self, required: bool) -> Self {
        self.core.node = self.core.node.required(required);
        self
    }

    pub fn invalid(mut self, message: impl Into<String>) -> Self {
        self.core.node.state.invalid = Some(message.into());
        self
    }

    pub fn clear_invalid(mut self) -> Self {
        self.core.node.state.invalid = None;
        self
    }

    pub fn on_select(mut self) -> Self {
        self.core.node = self.core.node.action(Action::SetValue);
        self
    }
}

role_builder_base!(CalendarBuilder => Calendar);
impl CalendarBuilder {
    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.core.node.value = Some(value.into());
        self
    }

    pub fn month(mut self, month: impl Into<String>) -> Self {
        self.core = self.core.prop("month", month);
        self
    }

    pub fn required(mut self, required: bool) -> Self {
        self.core.node = self.core.node.required(required);
        self
    }

    pub fn invalid(mut self, message: impl Into<String>) -> Self {
        self.core.node.state.invalid = Some(message.into());
        self
    }

    pub fn on_select(mut self) -> Self {
        self.core.node = self.core.node.action(Action::SetValue);
        self
    }
}

role_builder_base!(TimePickerBuilder => TimePicker);
impl TimePickerBuilder {
    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.core.node.value = Some(value.into());
        self
    }

    pub fn step(mut self, seconds: u32) -> Self {
        self.core = self.core.prop("step", seconds.clamp(1, 3600).to_string());
        self
    }

    pub fn required(mut self, required: bool) -> Self {
        self.core.node = self.core.node.required(required);
        self
    }

    pub fn invalid(mut self, message: impl Into<String>) -> Self {
        self.core.node.state.invalid = Some(message.into());
        self
    }

    pub fn clear_invalid(mut self) -> Self {
        self.core.node.state.invalid = None;
        self
    }

    pub fn on_change(mut self) -> Self {
        self.core.node = self.core.node.action(Action::SetValue);
        self
    }
}

role_builder_base!(ChipBuilder => Chip);
impl ChipBuilder {
    fn clear_variants(mut self) -> Self {
        for variant in ["filter", "choice", "input", "action"] {
            self.core = self.core.without_flag(variant);
        }
        self
    }

    pub fn filter(self) -> Self {
        self.clear_variants().flag_variant("filter")
    }

    pub fn choice(self) -> Self {
        self.clear_variants().flag_variant("choice")
    }

    pub fn input_chip(self) -> Self {
        self.clear_variants().flag_variant("input")
    }

    pub fn action_chip(self) -> Self {
        self.clear_variants().flag_variant("action")
    }

    fn flag_variant(mut self, name: &'static str) -> Self {
        self.core = self.core.flag(name);
        self
    }

    pub fn dismissible(mut self) -> Self {
        self.core = self.core.flag("dismissible");
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.core.node = self.core.node.selected(selected);
        self
    }

    pub fn on_click(mut self) -> Self {
        self.core.node = self.core.node.action(Action::Click);
        self
    }
}

role_builder_base!(ListBuilder => List);
impl ListBuilder {
    pub fn virtualized(mut self) -> Self {
        self.core = self.core.flag("virtual");
        self
    }

    pub fn max_height(mut self, height: u32) -> Self {
        self.core = self.core.prop("max-h", height.clamp(32, 4096).to_string());
        self
    }
}

role_builder_base!(ListItemBuilder => ListItem);
impl ListItemBuilder {
    pub fn swipe(mut self) -> Self {
        self.core = self.core.flag("swipe");
        self
    }

    pub fn gap(mut self, gap: u32) -> Self {
        self.core = self.core.prop("gap", gap.clamp(0, 96).to_string());
        self
    }

    pub fn detail(mut self, text: impl Into<String>) -> Self {
        self.core = self.core.text(text);
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.core.node = self.core.node.selected(selected);
        self
    }

    pub fn expanded(mut self, expanded: bool) -> Self {
        self.core.node = self.core.node.expanded(expanded);
        self
    }

    pub fn on_click(mut self) -> Self {
        self.core.node = self.core.node.action(Action::Click);
        self
    }

    pub fn on_select(mut self) -> Self {
        self.core.node = self.core.node.action(Action::Select);
        self
    }
}

role_builder_base!(ScrollBuilder => Scroll);
impl ScrollBuilder {
    pub fn horizontal(mut self) -> Self {
        self.core = self.core.flag("horizontal");
        self
    }

    pub fn max_width(mut self, width: u32) -> Self {
        self.core = self.core.prop("max-w", width.clamp(32, 4096).to_string());
        self
    }

    pub fn max_height(mut self, height: u32) -> Self {
        self.core = self.core.prop("max-h", height.clamp(32, 4096).to_string());
        self
    }
}

role_builder_base!(CardBuilder => Card);
impl CardBuilder {
    pub fn wide(mut self) -> Self {
        self.core = self.core.flag("wide");
        self
    }
}

role_builder_base!(IconBuilder => Icon);
impl IconBuilder {
    pub fn icon(mut self, icon: impl Into<String>) -> Self {
        self.core.node.value = Some(icon.into());
        self
    }

    pub fn small(mut self) -> Self {
        self.core = self.core.flag("sm").without_flag("lg");
        self
    }

    pub fn large(mut self) -> Self {
        self.core = self.core.flag("lg").without_flag("sm");
        self
    }

    pub fn muted(mut self) -> Self {
        self.core = self.core.flag("muted").without_flag("accent");
        self
    }

    pub fn accent(mut self) -> Self {
        self.core = self.core.flag("accent").without_flag("muted");
        self
    }
}

role_builder_base!(ImageBuilder => Image);
impl ImageBuilder {
    pub fn src(mut self, src: impl Into<String>) -> Self {
        self.core.node.value = Some(src.into());
        self
    }

    pub fn small(mut self) -> Self {
        for flag in ["sm", "md", "lg"] {
            self.core = self.core.without_flag(flag);
        }
        self.core = self.core.flag("sm");
        self
    }

    pub fn medium(mut self) -> Self {
        for flag in ["sm", "md", "lg"] {
            self.core = self.core.without_flag(flag);
        }
        self.core = self.core.flag("md");
        self
    }

    pub fn large(mut self) -> Self {
        for flag in ["sm", "md", "lg"] {
            self.core = self.core.without_flag(flag);
        }
        self.core = self.core.flag("lg");
        self
    }

    pub fn rounded(mut self) -> Self {
        self.core = self.core.flag("rounded");
        self
    }

    pub fn circle(mut self) -> Self {
        self.core = self.core.flag("circle");
        self
    }

    pub fn contain(mut self) -> Self {
        self.core = self.core.flag("contain");
        self
    }

    pub fn width(mut self, width: u32) -> Self {
        self.core = self.core.prop("w", width.clamp(16, 640).to_string());
        self
    }

    pub fn height(mut self, height: u32) -> Self {
        self.core = self.core.prop("h", height.clamp(16, 640).to_string());
        self
    }
}

role_builder_base!(TagBuilder => Tag);
impl TagBuilder {
    fn tone(mut self, name: &'static str) -> Self {
        for candidate in ["ink", "slate", "low", "live"] {
            self.core = self.core.without_flag(candidate);
        }
        self.core = self.core.flag(name);
        self
    }

    pub fn ink(self) -> Self {
        self.tone("ink")
    }

    pub fn slate(self) -> Self {
        self.tone("slate")
    }

    pub fn low(self) -> Self {
        self.tone("low")
    }

    pub fn live(self) -> Self {
        self.tone("live")
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.core.node = self.core.node.selected(selected);
        self
    }

    pub fn on_click(mut self) -> Self {
        self.core.node = self.core.node.action(Action::Click);
        self
    }
}

role_builder_base!(TooltipBuilder => Tooltip);
impl TooltipBuilder {
    fn placement(mut self, name: &'static str) -> Self {
        for candidate in ["top", "bottom", "left", "right"] {
            self.core = self.core.without_flag(candidate);
        }
        self.core = self.core.flag(name);
        self
    }

    pub fn top(self) -> Self {
        self.placement("top")
    }

    pub fn bottom(self) -> Self {
        self.placement("bottom")
    }

    pub fn left(self) -> Self {
        self.placement("left")
    }

    pub fn right(self) -> Self {
        self.placement("right")
    }

    pub fn body(mut self, body: impl Into<String>) -> Self {
        self.core.node.value = Some(body.into());
        self
    }
}

role_builder_base!(ProgressBuilder => Progress);
impl ProgressBuilder {
    pub fn value(mut self, value: impl ToString) -> Self {
        self.core.node.value = Some(value.to_string());
        self
    }

    pub fn percent(mut self, percent: f64) -> Self {
        self.core.node.value = Some(percent.clamp(0.0, 100.0).to_string());
        self
    }

    pub fn circular(mut self) -> Self {
        self.core = self.core.flag("circular");
        self
    }
}

role_builder_base!(SpinnerBuilder => Spinner);
impl SpinnerBuilder {
    fn size(mut self, flag: &'static str) -> Self {
        for candidate in ["sm", "md", "lg"] {
            self.core = self.core.without_flag(candidate);
        }
        self.core = self.core.flag(flag);
        self
    }

    pub fn small(self) -> Self {
        self.size("sm")
    }

    pub fn medium(self) -> Self {
        self.size("md")
    }

    pub fn large(self) -> Self {
        self.size("lg")
    }
}

role_builder_base!(SkeletonBuilder => Skeleton);
impl SkeletonBuilder {
    fn shape(mut self, flag: &'static str) -> Self {
        for candidate in ["line", "title", "circle", "pill", "block"] {
            self.core = self.core.without_flag(candidate);
        }
        self.core = self.core.flag(flag);
        self
    }

    pub fn line(self) -> Self {
        self.shape("line")
    }

    pub fn title(self) -> Self {
        self.shape("title")
    }

    pub fn circle(self) -> Self {
        self.shape("circle")
    }

    pub fn pill(self) -> Self {
        self.shape("pill")
    }

    pub fn block(self) -> Self {
        self.shape("block")
    }

    pub fn width(mut self, width: impl Into<String>) -> Self {
        self.core.node.value = Some(width.into());
        self
    }
}

role_builder_base!(AvatarBuilder => Avatar);
impl AvatarBuilder {
    fn size(mut self, flag: &'static str) -> Self {
        for candidate in ["sm", "md", "lg"] {
            self.core = self.core.without_flag(candidate);
        }
        self.core = self.core.flag(flag);
        self
    }

    fn status(mut self, flag: &'static str) -> Self {
        for candidate in ["online", "away", "offline"] {
            self.core = self.core.without_flag(candidate);
        }
        self.core = self.core.flag(flag);
        self
    }

    pub fn small(self) -> Self {
        self.size("sm")
    }

    pub fn medium(self) -> Self {
        self.size("md")
    }

    pub fn large(self) -> Self {
        self.size("lg")
    }

    pub fn online(self) -> Self {
        self.status("online")
    }

    pub fn away(self) -> Self {
        self.status("away")
    }

    pub fn offline(self) -> Self {
        self.status("offline")
    }

    pub fn image(mut self, src: impl Into<String>) -> Self {
        self.core.node.value = Some(src.into());
        self
    }
}

role_builder_base!(BannerBuilder => Banner);
impl BannerBuilder {
    pub fn inverse(mut self) -> Self {
        self.core = self.core.flag("inverse");
        self
    }

    pub fn body(mut self, body: impl Into<String>) -> Self {
        self.core.node.value = Some(body.into());
        self
    }

    pub fn busy(mut self, busy: bool) -> Self {
        self.core.node = self.core.node.busy(busy);
        self
    }
}

role_builder_base!(DrawerBuilder => Drawer);
impl DrawerBuilder {
    pub fn left(mut self) -> Self {
        self.core = self.core.flag("left");
        self
    }
}

role_builder_base!(PopupMenuBuilder => PopupMenu);
impl PopupMenuBuilder {
    pub fn expanded(mut self, expanded: bool) -> Self {
        self.core.node = self.core.node.expanded(expanded);
        self
    }
}

role_builder_base!(PaginationBuilder => Pagination);
impl PaginationBuilder {
    pub fn pages(mut self, pages: u32) -> Self {
        self.core = self
            .core
            .prop("pages", pages.clamp(1, 1_000_000).to_string());
        self
    }

    pub fn current(mut self, current: u32) -> Self {
        self.core.node.value = Some(current.max(1).to_string());
        self
    }

    pub fn on_select(mut self) -> Self {
        self.core.node = self.core.node.action(Action::SetValue);
        self
    }
}

role_builder_base!(RatingBuilder => Rating);
impl RatingBuilder {
    pub fn value(mut self, value: impl ToString) -> Self {
        self.core.node.value = Some(value.to_string());
        self
    }

    pub fn max(mut self, max: u32) -> Self {
        self.core = self.core.prop("max", max.clamp(1, 10).to_string());
        self
    }

    pub fn on_select(mut self) -> Self {
        self.core.node = self.core.node.action(Action::SetValue);
        self
    }
}

role_builder_base!(OtpInputBuilder => OtpInput);
impl OtpInputBuilder {
    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.core.node.value = Some(value.into());
        self
    }

    pub fn length(mut self, length: u32) -> Self {
        self.core = self.core.prop("length", length.clamp(4, 10).to_string());
        self
    }

    pub fn required(mut self, required: bool) -> Self {
        self.core.node = self.core.node.required(required);
        self
    }

    pub fn invalid(mut self, message: impl Into<String>) -> Self {
        self.core.node.state.invalid = Some(message.into());
        self
    }

    pub fn clear_invalid(mut self) -> Self {
        self.core.node.state.invalid = None;
        self
    }

    pub fn on_change(mut self) -> Self {
        self.core.node = self.core.node.action(Action::SetText);
        self
    }
}

role_builder_base!(ColorPickerBuilder => ColorPicker);
impl ColorPickerBuilder {
    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.core.node.value = Some(value.into());
        self
    }

    pub fn required(mut self, required: bool) -> Self {
        self.core.node = self.core.node.required(required);
        self
    }

    pub fn invalid(mut self, message: impl Into<String>) -> Self {
        self.core.node.state.invalid = Some(message.into());
        self
    }

    pub fn clear_invalid(mut self) -> Self {
        self.core.node.state.invalid = None;
        self
    }

    pub fn on_change(mut self) -> Self {
        self.core.node = self.core.node.action(Action::SetValue);
        self
    }
}

role_builder_base!(TagInputBuilder => TagInput);
impl TagInputBuilder {
    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.core.node.value = Some(value.into());
        self
    }

    pub fn placeholder(mut self, text: impl Into<String>) -> Self {
        self.core = self.core.text(text);
        self
    }

    pub fn required(mut self, required: bool) -> Self {
        self.core.node = self.core.node.required(required);
        self
    }

    pub fn read_only(mut self, read_only: bool) -> Self {
        self.core.node.state.read_only = read_only;
        self
    }

    pub fn invalid(mut self, message: impl Into<String>) -> Self {
        self.core.node.state.invalid = Some(message.into());
        self
    }

    pub fn clear_invalid(mut self) -> Self {
        self.core.node.state.invalid = None;
        self
    }

    pub fn on_change(mut self) -> Self {
        self.core.node = self.core.node.action(Action::SetText);
        self
    }
}

role_builder_base!(MaskedInputBuilder => MaskedInput);
impl MaskedInputBuilder {
    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.core.node.value = Some(value.into());
        self
    }

    pub fn mask(mut self, mask: impl Into<String>) -> Self {
        self.core = self.core.text(mask);
        self
    }

    pub fn required(mut self, required: bool) -> Self {
        self.core.node = self.core.node.required(required);
        self
    }

    pub fn invalid(mut self, message: impl Into<String>) -> Self {
        self.core.node.state.invalid = Some(message.into());
        self
    }

    pub fn clear_invalid(mut self) -> Self {
        self.core.node.state.invalid = None;
        self
    }

    pub fn on_change(mut self) -> Self {
        self.core.node = self.core.node.action(Action::SetText);
        self
    }
}

role_builder_base!(MultiSelectBuilder => MultiSelect);
impl MultiSelectBuilder {
    pub fn hint(mut self, text: impl Into<String>) -> Self {
        self.core = self.core.text(text);
        self
    }

    pub fn expanded(mut self, expanded: bool) -> Self {
        self.core.node = self.core.node.expanded(expanded);
        self
    }

    pub fn required(mut self, required: bool) -> Self {
        self.core.node = self.core.node.required(required);
        self
    }

    pub fn invalid(mut self, message: impl Into<String>) -> Self {
        self.core.node.state.invalid = Some(message.into());
        self
    }

    pub fn clear_invalid(mut self) -> Self {
        self.core.node.state.invalid = None;
        self
    }

    pub fn on_select(mut self) -> Self {
        // The collapsed trigger opens the option list with a click action, matching
        // `render_multi_select`; option toggles remain on the checkbox children.
        self.core.node = self.core.node.action(Action::Click);
        self
    }
}

role_builder_base!(CodeViewerBuilder => CodeViewer);
impl CodeViewerBuilder {
    pub fn code(mut self, code: impl Into<String>) -> Self {
        self.core.node.value = Some(code.into());
        self
    }

    pub fn diff(mut self, diff: bool) -> Self {
        self.core = if diff {
            self.core.flag("diff")
        } else {
            self.core.without_flag("diff")
        };
        self
    }

    pub fn lang(mut self, lang: impl Into<String>) -> Self {
        let lang = lang.into();
        self.core = if lang.is_empty() {
            self.core.without_prop("lang")
        } else {
            self.core.prop("lang", lang)
        };
        self
    }
}

role_builder_base!(RichTextBuilder => RichText);
impl RichTextBuilder {
    pub fn markdown(mut self, markdown: impl Into<String>) -> Self {
        self.core.node.value = Some(markdown.into());
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::props::PropDiagnosticKind;

    #[test]
    fn button_builder_encodes_small_busy_and_actions() {
        let node = ButtonBuilder::new("screens.Demo/save", "Save")
            .small()
            .busy(true)
            .on_click()
            .build();
        assert_eq!(node.role, Role::Button);
        assert_eq!(node.id, "screens.Demo/save");
        assert_eq!(node.description.as_deref(), Some("small"));
        assert!(node.state.busy);
        assert_eq!(node.actions, vec![Action::Click]);
        assert!(node.validate_props().is_empty());

        let via_into: Node = ButtonBuilder::new("b", "Go").into();
        assert_eq!(via_into.role, Role::Button);
    }

    #[test]
    fn icon_button_builder_defaults_icon_and_builds_tooltip() {
        let node = IconButtonBuilder::new("actions/add", "Create task")
            .primary()
            .large()
            .busy(true)
            .tooltip("Create a task")
            .on_click()
            .build();
        assert_eq!(node.value.as_deref(), Some("plus"));
        assert_eq!(node.description.as_deref(), Some("primary lg"));
        assert_eq!(node.children.len(), 1);
        assert_eq!(node.children[0].role, Role::Tooltip);
        assert_eq!(node.children[0].id, "actions/add/tooltip");
        assert!(node.validate_props().is_empty());

        let ghost = IconButtonBuilder::new("x", "More")
            .icon("more")
            .primary()
            .ghost()
            .small()
            .build();
        assert_eq!(ghost.description.as_deref(), Some("ghost sm"));
        assert_eq!(ghost.value.as_deref(), Some("more"));

        let default_icon = IconButtonBuilder::new("d", "Default").build();
        assert_eq!(default_icon.value.as_deref(), Some("plus"));
        assert!(default_icon.validate_props().is_empty());
    }

    #[test]
    fn text_input_builder_builds_schema_valid_props() {
        let node = TextInputBuilder::new("form/email", "Email")
            .value("ada@example.com")
            .hint("name@company.com")
            .password()
            .clear()
            .mono()
            .counter()
            .max_length(20)
            .prefix("#")
            .suffix("rows")
            .required(true)
            .invalid("Email is required")
            .on_change()
            .build();
        assert_eq!(node.role, Role::TextInput);
        assert_eq!(node.value.as_deref(), Some("ada@example.com"));
        let description = node.description.as_deref().unwrap();
        for expected in [
            "password",
            "clear",
            "mono",
            "counter",
            "maxlength=20",
            "prefix=#",
            "suffix=rows",
            "name@company.com",
        ] {
            assert!(
                description.contains(expected),
                "missing {expected} in {description}"
            );
        }
        assert!(node.state.required);
        assert_eq!(node.state.invalid.as_deref(), Some("Email is required"));
        assert_eq!(node.actions, vec![Action::SetText]);
        assert!(node.validate_props().is_empty());

        let parsed = node.parse_props();
        assert_eq!(parsed.free_text, "name@company.com");
        assert!(parsed.has_flag("password"));
        assert_eq!(parsed.u32("maxlength"), Some(20));
    }

    #[test]
    fn textarea_builder_sets_state_and_hint() {
        let node = TextareaBuilder::new("form/desc", "Description")
            .value("Hello")
            .hint("Add details")
            .required(true)
            .read_only(true)
            .invalid("Too short")
            .on_change()
            .build();
        assert_eq!(node.description.as_deref(), Some("Add details"));
        assert!(node.state.required);
        assert!(node.state.read_only);
        assert_eq!(node.state.invalid.as_deref(), Some("Too short"));
        assert_eq!(node.actions, vec![Action::SetText]);
        assert!(node.validate_props().is_empty());
    }

    #[test]
    fn toggle_builders_set_checked_state_and_copy() {
        let checkbox = CheckboxBuilder::new("row/done", "Done")
            .checked(true)
            .copy("Mark complete")
            .required(true)
            .on_click()
            .build();
        assert_eq!(checkbox.state.checked, Some(true));
        assert_eq!(checkbox.description.as_deref(), Some("Mark complete"));
        assert_eq!(checkbox.actions, vec![Action::Click]);
        assert!(checkbox.validate_props().is_empty());

        let switch = SwitchBuilder::new("prefs/notify", "Notify")
            .checked(false)
            .copy("Email me")
            .invalid("Required")
            .on_click()
            .build();
        assert_eq!(switch.state.checked, Some(false));
        assert_eq!(switch.state.invalid.as_deref(), Some("Required"));
        assert!(switch.validate_props().is_empty());

        let radio = RadioBuilder::new("prefs/high", "High")
            .checked(true)
            .copy("Urgent")
            .on_click()
            .build();
        assert_eq!(radio.role, Role::Radio);
        assert_eq!(radio.state.checked, Some(true));
        assert!(radio.validate_props().is_empty());
    }

    #[test]
    fn combobox_builder_formats_options_and_actions() {
        let node = ComboboxBuilder::new("toolbar/filter", "Priority")
            .value("High")
            .options(["Low", "Normal", "High"])
            .required(true)
            .on_select()
            .build();
        assert_eq!(node.value.as_deref(), Some("High"));
        assert_eq!(
            node.description.as_deref(),
            Some("Options: Low, Normal, High")
        );
        assert_eq!(node.actions, vec![Action::SetValue]);
        assert!(node.state.required);
        assert!(node.validate_props().is_empty());

        let custom = ComboboxBuilder::new("c", "Status")
            .hint("Options: All, Open, Done")
            .on_click()
            .build();
        assert_eq!(
            custom.description.as_deref(),
            Some("Options: All, Open, Done")
        );
        assert_eq!(custom.actions, vec![Action::Click]);
    }

    #[test]
    fn table_header_row_cell_builders_compose() {
        let table = TableBuilder::new("tasks", "Tasks")
            .sticky()
            .virtualized()
            .dense()
            .striped()
            .page_slice(2, 10)
            .column(
                ColumnHeaderBuilder::new("tasks/header/name", "Name")
                    .width(140)
                    .pin_left()
                    .sort_direction(SortDirection::Asc),
            )
            .column(ColumnHeaderBuilder::new("tasks/header/secret", "Secret").hidden())
            .column(ColumnHeaderBuilder::new("tasks/header/due", "Due").pin(PinSide::Right))
            .row(
                RowBuilder::new("tasks/row/1", "Row one")
                    .selected(true)
                    .depth(2)
                    .expanded(true)
                    .cell(CellBuilder::new("tasks/row/1/name", "Name").value("Alpha"))
                    .cell(
                        CellBuilder::new("tasks/row/1/due", "Due")
                            .value("2026-12-25")
                            .editable(true),
                    ),
            )
            .empty("No tasks.");
        let node = table.build();
        assert_eq!(node.role, Role::Table);
        assert_eq!(
            node.description.as_deref(),
            Some("sticky virtual dense striped page=2 page-size=10")
        );
        let header = &node.children[0];
        assert_eq!(header.description.as_deref(), Some("w=140 pin=left"));
        assert_eq!(header.value.as_deref(), Some("asc"));
        assert_eq!(header.actions, vec![Action::Click]);
        let hidden = &node.children[1];
        assert_eq!(hidden.description.as_deref(), Some("hidden"));
        let row = &node.children[3];
        assert_eq!(row.role, Role::Row);
        assert_eq!(row.description.as_deref(), Some("depth=2"));
        assert!(row.state.selected);
        assert_eq!(row.state.expanded, Some(true));
        let cell = &row.children[1];
        assert_eq!(cell.role, Role::Cell);
        assert_eq!(cell.value.as_deref(), Some("2026-12-25"));
        assert_eq!(cell.actions, vec![Action::SetText]);
        let empty = &node.children[4];
        assert_eq!(empty.role, Role::Status);
        assert_eq!(empty.label, "No tasks.");
        assert!(node.validate_props().is_empty());

        let row_only = RowBuilder::new("r", "Row").depth(99).on_select().build();
        assert_eq!(row_only.description.as_deref(), Some("depth=99"));
        assert_eq!(row_only.actions, vec![Action::Select]);

        let wide_header = ColumnHeaderBuilder::new("h", "H")
            .width(9000)
            .pin_right()
            .build();
        assert_eq!(wide_header.description.as_deref(), Some("w=960 pin=right"));
        assert!(wide_header.validate_props().is_empty());
    }

    #[test]
    fn dialog_and_toast_builders_attach_actions_and_fields() {
        let dialog = DialogBuilder::new("dialog.Task", "Create task")
            .text_input(
                TextInputBuilder::new("dialog.Task/title", "Title")
                    .value("Ship")
                    .required(true)
                    .invalid("title cannot be empty"),
            )
            .textarea(TextareaBuilder::new("dialog.Task/notes", "Notes").hint("Optional"))
            .combobox(
                ComboboxBuilder::new("dialog.Task/priority", "Priority")
                    .value("High")
                    .options(["Low", "Normal", "High"]),
            )
            .checkbox(CheckboxBuilder::new("dialog.Task/done", "Done").checked(true))
            .secondary_button("dialog.Task/cancel", "Cancel")
            .save_button("Save");
        let node = dialog.build();
        assert_eq!(node.role, Role::Dialog);
        assert_eq!(node.children.len(), 6);
        assert_eq!(node.children[4].role, Role::Button);
        assert_eq!(node.children[4].actions, vec![Action::Click]);
        assert_eq!(node.children[5].id, "dialog.Task/primary");
        assert_eq!(node.children[5].label, "Save");
        assert!(node.validate_props().is_empty());

        let toast = ToastBuilder::new("toast/1", "Deleted 1 task")
            .dismissible()
            .action_button("toast/1/undo", "Undo")
            .build();
        assert_eq!(toast.actions, vec![Action::Click]);
        assert_eq!(toast.children.len(), 1);
        assert_eq!(toast.children[0].role, Role::Button);
        assert_eq!(toast.children[0].actions, vec![Action::Click]);
        assert!(toast.validate_props().is_empty());
    }

    #[test]
    fn badge_and_layout_builders_emit_tokens() {
        let badge = BadgeBuilder::new("inbox", "Inbox")
            .value("3")
            .accent()
            .dot()
            .child(ButtonBuilder::new("open", "Open").on_click())
            .build();
        assert_eq!(badge.description.as_deref(), Some("accent dot"));
        assert_eq!(badge.value.as_deref(), Some("3"));
        assert_eq!(badge.children.len(), 1);
        assert_eq!(badge.children[0].role, Role::Button);
        assert!(badge.validate_props().is_empty());

        let stack = StackBuilder::new("stack", "Summary")
            .align(Alignment::TopRight)
            .center()
            .child(PositionedBuilder::new("pos", "").align(Alignment::BottomRight))
            .build();
        assert_eq!(stack.description.as_deref(), Some("center"));
        assert_eq!(stack.children.len(), 1);

        let grid = GridBuilder::new("grid", "Grid")
            .cols(99)
            .gap(999)
            .fallback_cols(1)
            .child(TextInputBuilder::new("gf", "Field").value("x"))
            .build();
        assert_eq!(grid.description.as_deref(), Some("cols=12 gap=96"));
        assert_eq!(grid.value.as_deref(), Some("1"));
        assert!(grid.validate_props().is_empty());

        let wrap = WrapBuilder::new("wrap", "Wrap")
            .gap(8)
            .start()
            .end()
            .build();
        assert_eq!(wrap.description.as_deref(), Some("gap=8 end"));
        assert!(wrap.validate_props().is_empty());

        let padding = PaddingBuilder::new("pad", "Pad")
            .all(8)
            .x(16)
            .y(24)
            .top(4)
            .right(2)
            .bottom(6)
            .left(10)
            .fallback(12)
            .build();
        assert_eq!(
            padding.description.as_deref(),
            Some("p=8 px=16 py=24 pt=4 pr=2 pb=6 pl=10")
        );
        assert_eq!(padding.value.as_deref(), Some("12"));
        assert!(padding.validate_props().is_empty());

        let row = RowBuilder::new("row", "Row")
            .child(ButtonBuilder::new("a", "A"))
            .child(ButtonBuilder::new("b", "B"))
            .build();
        assert_eq!(row.children.len(), 2);
        assert_eq!(row.role, Role::Row);

        let cell = CellBuilder::new("cell", "Cell")
            .value("Text")
            .on_text_edit()
            .on_value_edit()
            .build();
        assert_eq!(cell.actions, vec![Action::SetText, Action::SetValue]);
    }

    #[test]
    fn try_build_reports_schema_diagnostics() {
        let invalid = ButtonBuilder::new("button", "").try_build().unwrap_err();
        assert_eq!(invalid.len(), 1);
        assert!(matches!(
            invalid[0].kind,
            PropDiagnosticKind::MissingField { .. }
        ));
        assert!(invalid[0].message.contains("label"));

        let ok = CheckboxBuilder::new("c", "Check").checked(true).try_build();
        assert!(ok.is_ok());
    }

    #[test]
    fn alignment_and_pin_round_trip() {
        for alignment in Alignment::ALL {
            assert_eq!(Alignment::parse(alignment.as_token()), Some(alignment));
        }
        assert_eq!(Alignment::parse("nope"), None);
        assert_eq!(PinSide::parse("left"), Some(PinSide::Left));
        assert_eq!(PinSide::parse("right"), Some(PinSide::Right));
        assert_eq!(PinSide::parse("middle"), None);
    }

    #[test]
    fn role_builder_covers_all_roles_with_schema_valid_defaults() {
        for role in Role::ALL {
            assert_eq!(role.builder("test/node", "Label").role(), role);
            let node = role.builder("test/node", "Label").build();
            assert_eq!(node.role, role);
            let diagnostics = node.validate_props();
            assert!(
                diagnostics.is_empty(),
                "Role::{} generic builder produced invalid props: {diagnostics:?}",
                role.as_str()
            );
            assert!(
                role.builder("test/node", "Label").try_build().is_ok(),
                "Role::{} try_build failed",
                role.as_str()
            );
            let via_into: Node = role.builder("test/node", "Label").into();
            assert_eq!(via_into.role, role);
        }
        let icon = Role::IconButton.builder("icon", "Add").build();
        assert_eq!(icon.value.as_deref(), Some("plus"));
        assert!(icon.validate_props().is_empty());

        let table = Role::Table
            .builder("table", "Tasks")
            .flag("sticky")
            .prop("page-size", "10")
            .child(Role::Status.builder("empty", "No rows"))
            .try_build()
            .unwrap();
        assert_eq!(table.description.as_deref(), Some("sticky page-size=10"));
        assert_eq!(table.children.len(), 1);
    }

    #[test]
    fn every_dedicated_builder_has_valid_default_props() {
        macro_rules! check {
            ($($builder:ident),* $(,)?) => {
                $({
                    let node = $builder::new("test", "Label").build();
                    let diagnostics = node.validate_props();
                    assert!(
                        diagnostics.is_empty(),
                        "{} default build invalid: {diagnostics:?}",
                        stringify!($builder)
                    );
                    let from_into: Node = $builder::new("test", "Label").into();
                    assert_eq!(from_into.role, node.role);
                })*
            };
        }
        check!(
            AppBarBuilder,
            AvatarBuilder,
            BadgeBuilder,
            BannerBuilder,
            BottomSheetBuilder,
            BreadcrumbBuilder,
            ButtonBuilder,
            CalendarBuilder,
            CanvasBuilder,
            CardBuilder,
            CarouselBuilder,
            CellBuilder,
            ChartBuilder,
            CheckboxBuilder,
            ChipBuilder,
            CodeViewerBuilder,
            ColorPickerBuilder,
            ColumnHeaderBuilder,
            ComboboxBuilder,
            CommandPaletteBuilder,
            ConfirmDialogBuilder,
            ContextMenuBuilder,
            DatePickerBuilder,
            DialogBuilder,
            DrawerBuilder,
            EmptyBuilder,
            ExpansionTileBuilder,
            FormBuilder,
            FormFieldBuilder,
            GridBuilder,
            HeadingBuilder,
            HeatmapBuilder,
            HoverCardBuilder,
            IconBuilder,
            IconButtonBuilder,
            ImageBuilder,
            ListBuilder,
            ListItemBuilder,
            LoadingOverlayBuilder,
            MapBuilder,
            MaskedInputBuilder,
            MultiSelectBuilder,
            NavigationBarBuilder,
            NavigationDrawerBuilder,
            NavigationRailBuilder,
            NumberInputBuilder,
            OtpInputBuilder,
            PaddingBuilder,
            PaginationBuilder,
            PopupMenuBuilder,
            PopoverBuilder,
            PositionedBuilder,
            ProgressBuilder,
            RadioBuilder,
            RatingBuilder,
            RefreshIndicatorBuilder,
            RichTextBuilder,
            RowBuilder,
            ScaffoldBuilder,
            ScreenBuilder,
            ScrollBuilder,
            ScrollbarBuilder,
            SearchBuilder,
            SegmentedButtonBuilder,
            SeparatorBuilder,
            SkeletonBuilder,
            SliderBuilder,
            SpacerBuilder,
            SpinnerBuilder,
            StackBuilder,
            StatisticBuilder,
            StatusBuilder,
            StepperBuilder,
            SwitchBuilder,
            TabBuilder,
            TabListBuilder,
            TabPanelBuilder,
            TableBuilder,
            TagBuilder,
            TagInputBuilder,
            TextBuilder,
            TextInputBuilder,
            TextareaBuilder,
            TimePickerBuilder,
            TimelineBuilder,
            ToastBuilder,
            ToolbarBuilder,
            TooltipBuilder,
            TreeViewBuilder,
            UploadBuilder,
            VideoBuilder,
            WebViewBuilder,
            WindowBuilder,
            WrapBuilder,
        );
    }

    #[test]
    fn extended_typed_builders_cover_common_controls_and_constraints() {
        let slider = SliderBuilder::new("slider", "Progress")
            .value(40)
            .min(-10.0)
            .max(110.0)
            .step(5.0)
            .suffix("%")
            .required(true)
            .invalid("Pick a value")
            .on_change()
            .try_build()
            .unwrap();
        assert_eq!(slider.value.as_deref(), Some("40"));
        assert_eq!(
            slider.description.as_deref(),
            Some("min=-10 max=110 step=5 suffix=%")
        );

        let date = DatePickerBuilder::new("date", "Due date")
            .value("2026-12-25")
            .month("2026-12")
            .required(true)
            .on_select()
            .try_build()
            .unwrap();
        assert_eq!(date.value.as_deref(), Some("2026-12-25"));
        assert_eq!(date.description.as_deref(), Some("month=2026-12"));

        let chip = ChipBuilder::new("chip", "Open")
            .filter()
            .selected(true)
            .on_click()
            .try_build()
            .unwrap();
        assert_eq!(chip.description.as_deref(), Some("filter"));

        let list_item = ListItemBuilder::new("item", "Row")
            .swipe()
            .gap(8)
            .detail("Meta")
            .on_select()
            .try_build()
            .unwrap();
        assert_eq!(list_item.description.as_deref(), Some("swipe gap=8 Meta"));

        let code = CodeViewerBuilder::new("code", "Patch")
            .code("+let a = 1;")
            .diff(true)
            .lang("rust")
            .try_build()
            .unwrap();
        assert_eq!(code.description.as_deref(), Some("diff lang=rust"));

        let invalid = DatePickerBuilder::new("bad", "Bad")
            .month("not-a-month")
            .try_build()
            .unwrap_err();
        assert_eq!(invalid[0].code(), "props/invalid-value");

        let multi = MultiSelectBuilder::new("multi", "Priority")
            .hint("Pick priorities")
            .expanded(false)
            .required(true)
            .on_select()
            .child(
                CheckboxBuilder::new("multi/high", "High")
                    .checked(true)
                    .on_click(),
            )
            .try_build()
            .unwrap();
        assert_eq!(multi.actions, vec![Action::Click]);
        assert_eq!(multi.state.expanded, Some(false));
        assert_eq!(multi.description.as_deref(), Some("Pick priorities"));
        assert!(multi.validate_props().is_empty());
    }
}
