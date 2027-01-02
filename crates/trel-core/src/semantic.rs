use crate::Action;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Role of a semantic node. Shared by the semantic tree, the accessibility projection
/// and test selectors.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Window,
    Screen,
    Toolbar,
    Heading,
    Text,
    Button,
    IconButton,
    TextInput,
    Textarea,
    Combobox,
    Checkbox,
    Radio,
    Switch,
    Table,
    ColumnHeader,
    Row,
    Cell,
    Tag,
    Avatar,
    Progress,
    Spinner,
    Skeleton,
    Scrollbar,
    Card,
    Banner,
    Tooltip,
    Dialog,
    Drawer,
    Status,
    Empty,
    Toast,
    List,
    ListItem,
    TabList,
    Tab,
    Separator,
    Stack,
    Positioned,
    Grid,
    Wrap,
    Padding,
    Spacer,
    Scroll,
    Icon,
    Image,
    Badge,
    Slider,
    NumberInput,
    Search,
    MultiSelect,
    SegmentedButton,
    DatePicker,
    TimePicker,
    PopupMenu,
    BottomSheet,
    LoadingOverlay,
    ConfirmDialog,
    Form,
    FormField,
    Pagination,
    ExpansionTile,
    Breadcrumb,
    TreeView,
    Stepper,
    Chip,
    Upload,
    ColorPicker,
    Rating,
    TagInput,
    MaskedInput,
    OtpInput,
    Timeline,
    Carousel,
    Calendar,
    Statistic,
    Chart,
    Heatmap,
    CodeViewer,
    RichText,
    TabPanel,
    Popover,
    HoverCard,
    CommandPalette,
    ContextMenu,
    RefreshIndicator,
    AppBar,
    NavigationBar,
    NavigationRail,
    NavigationDrawer,
    Scaffold,
    Map,
    WebView,
    Video,
    Canvas,
}

impl Role {
    pub const ALL: [Role; 94] = [
        Role::Window,
        Role::Screen,
        Role::Toolbar,
        Role::Heading,
        Role::Text,
        Role::Button,
        Role::IconButton,
        Role::TextInput,
        Role::Textarea,
        Role::Combobox,
        Role::Checkbox,
        Role::Radio,
        Role::Switch,
        Role::Table,
        Role::ColumnHeader,
        Role::Row,
        Role::Cell,
        Role::Tag,
        Role::Avatar,
        Role::Progress,
        Role::Spinner,
        Role::Skeleton,
        Role::Scrollbar,
        Role::Card,
        Role::Banner,
        Role::Tooltip,
        Role::Dialog,
        Role::Drawer,
        Role::Status,
        Role::Empty,
        Role::Toast,
        Role::List,
        Role::ListItem,
        Role::TabList,
        Role::Tab,
        Role::Separator,
        Role::Stack,
        Role::Positioned,
        Role::Grid,
        Role::Wrap,
        Role::Padding,
        Role::Spacer,
        Role::Scroll,
        Role::Icon,
        Role::Image,
        Role::Badge,
        Role::Slider,
        Role::NumberInput,
        Role::Search,
        Role::MultiSelect,
        Role::SegmentedButton,
        Role::DatePicker,
        Role::TimePicker,
        Role::PopupMenu,
        Role::BottomSheet,
        Role::LoadingOverlay,
        Role::ConfirmDialog,
        Role::Form,
        Role::FormField,
        Role::Pagination,
        Role::ExpansionTile,
        Role::Breadcrumb,
        Role::TreeView,
        Role::Stepper,
        Role::Chip,
        Role::Upload,
        Role::ColorPicker,
        Role::Rating,
        Role::TagInput,
        Role::MaskedInput,
        Role::OtpInput,
        Role::Timeline,
        Role::Carousel,
        Role::Calendar,
        Role::Statistic,
        Role::Chart,
        Role::Heatmap,
        Role::CodeViewer,
        Role::RichText,
        Role::TabPanel,
        Role::Popover,
        Role::HoverCard,
        Role::CommandPalette,
        Role::ContextMenu,
        Role::RefreshIndicator,
        Role::AppBar,
        Role::NavigationBar,
        Role::NavigationRail,
        Role::NavigationDrawer,
        Role::Scaffold,
        Role::Map,
        Role::WebView,
        Role::Video,
        Role::Canvas,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Role::Window => "window",
            Role::Screen => "screen",
            Role::Toolbar => "toolbar",
            Role::Heading => "heading",
            Role::Text => "text",
            Role::Button => "button",
            Role::IconButton => "icon_button",
            Role::TextInput => "text_input",
            Role::Textarea => "textarea",
            Role::Combobox => "combobox",
            Role::Checkbox => "checkbox",
            Role::Radio => "radio",
            Role::Switch => "switch",
            Role::Table => "table",
            Role::ColumnHeader => "column_header",
            Role::Row => "row",
            Role::Cell => "cell",
            Role::Tag => "tag",
            Role::Avatar => "avatar",
            Role::Progress => "progress",
            Role::Spinner => "spinner",
            Role::Skeleton => "skeleton",
            Role::Scrollbar => "scrollbar",
            Role::Card => "card",
            Role::Banner => "banner",
            Role::Tooltip => "tooltip",
            Role::Dialog => "dialog",
            Role::Drawer => "drawer",
            Role::Status => "status",
            Role::Empty => "empty",
            Role::Toast => "toast",
            Role::List => "list",
            Role::ListItem => "list_item",
            Role::TabList => "tab_list",
            Role::Tab => "tab",
            Role::Separator => "separator",
            Role::Stack => "stack",
            Role::Positioned => "positioned",
            Role::Grid => "grid",
            Role::Wrap => "wrap",
            Role::Padding => "padding",
            Role::Spacer => "spacer",
            Role::Scroll => "scroll",
            Role::Icon => "icon",
            Role::Image => "image",
            Role::Badge => "badge",
            Role::Slider => "slider",
            Role::NumberInput => "number_input",
            Role::Search => "search",
            Role::MultiSelect => "multi_select",
            Role::SegmentedButton => "segmented_button",
            Role::DatePicker => "date_picker",
            Role::TimePicker => "time_picker",
            Role::PopupMenu => "popup_menu",
            Role::BottomSheet => "bottom_sheet",
            Role::LoadingOverlay => "loading_overlay",
            Role::ConfirmDialog => "confirm_dialog",
            Role::Form => "form",
            Role::FormField => "form_field",
            Role::Pagination => "pagination",
            Role::ExpansionTile => "expansion_tile",
            Role::Breadcrumb => "breadcrumb",
            Role::TreeView => "tree_view",
            Role::Stepper => "stepper",
            Role::Chip => "chip",
            Role::Upload => "upload",
            Role::ColorPicker => "color_picker",
            Role::Rating => "rating",
            Role::TagInput => "tag_input",
            Role::MaskedInput => "masked_input",
            Role::OtpInput => "otp_input",
            Role::Timeline => "timeline",
            Role::Carousel => "carousel",
            Role::Calendar => "calendar",
            Role::Statistic => "statistic",
            Role::Chart => "chart",
            Role::Heatmap => "heatmap",
            Role::CodeViewer => "code_viewer",
            Role::RichText => "rich_text",
            Role::TabPanel => "tab_panel",
            Role::Popover => "popover",
            Role::HoverCard => "hover_card",
            Role::CommandPalette => "command_palette",
            Role::ContextMenu => "context_menu",
            Role::RefreshIndicator => "refresh_indicator",
            Role::AppBar => "app_bar",
            Role::NavigationBar => "navigation_bar",
            Role::NavigationRail => "navigation_rail",
            Role::NavigationDrawer => "navigation_drawer",
            Role::Scaffold => "scaffold",
            Role::Map => "map",
            Role::WebView => "web_view",
            Role::Video => "video",
            Role::Canvas => "canvas",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|r| r.as_str() == s)
    }
}

/// Trust level of the content carried by a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trust {
    /// Framework-generated or static application chrome (labels, button text).
    Chrome,
    /// Data the app computed from its own store.
    AppData,
    /// Content entered by a user or an external party.
    UserContent,
    /// Content generated by an agent that is being displayed.
    AgentOutput,
}

impl Trust {
    pub fn as_str(self) -> &'static str {
        match self {
            Trust::Chrome => "chrome",
            Trust::AppData => "app_data",
            Trust::UserContent => "user_content",
            Trust::AgentOutput => "agent_output",
        }
    }
}

/// Where a piece of content came from. Mandatory on every semantic node.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Origin {
    pub trust: Trust,
    pub source: String,
    pub author: String,
}

impl Origin {
    pub fn chrome(source: impl Into<String>) -> Self {
        Self {
            trust: Trust::Chrome,
            source: source.into(),
            author: "system".into(),
        }
    }

    pub fn app_data(source: impl Into<String>) -> Self {
        Self {
            trust: Trust::AppData,
            source: source.into(),
            author: "system".into(),
        }
    }

    pub fn user_content(source: impl Into<String>) -> Self {
        Self {
            trust: Trust::UserContent,
            source: source.into(),
            author: "user".into(),
        }
    }

    pub fn agent_output(source: impl Into<String>, author: impl Into<String>) -> Self {
        Self {
            trust: Trust::AgentOutput,
            source: source.into(),
            author: author.into(),
        }
    }
}

impl Default for Origin {
    fn default() -> Self {
        Self::chrome("framework")
    }
}

/// Pointer back to the spec (and later the generated code line) that produced this node.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spec: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

impl Source {
    pub fn spec(pointer: impl Into<String>) -> Self {
        Self {
            spec: Some(pointer.into()),
            code: None,
        }
    }
}

/// Interaction state of a semantic node. Serialized compactly.
///
/// The durable states (`enabled`, `focused`, `selected`, `checked`, `expanded`,
/// `required`, `read_only`, `busy`, `invalid`) describe application-level semantics.
/// The transient pointer/drag states (`hovered`, `pressed`, `dragging`, `drop_target`)
/// are optional semantic-tree mirrors of host interaction: renderers may keep purely
/// visual hover/press feedback renderer-local (CSS `:hover`/`:active`, native hover
/// style) without writing it into the tree. Hosts, tests and agents that need to
/// observe or drive hover/press/drag state set these fields explicitly. All four
/// default to `false`, are omitted from JSON when false, and old JSON without them
/// still deserializes. Setting one requires a role whose schema declares the matching
/// [`crate::props::StateField`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeState {
    pub enabled: bool,
    pub focused: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub selected: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expanded: Option<bool>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub required: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub read_only: bool,
    /// Transient loading state (buttons show an inline spinner, banners swap their marker).
    #[serde(default, skip_serializing_if = "is_false")]
    pub busy: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invalid: Option<String>,
    /// Transient pointer-hover semantic state.
    #[serde(default, skip_serializing_if = "is_false")]
    pub hovered: bool,
    /// Transient pointer/activation press semantic state.
    #[serde(default, skip_serializing_if = "is_false")]
    pub pressed: bool,
    /// Transient drag-source state (for example a kanban card or list item).
    #[serde(default, skip_serializing_if = "is_false")]
    pub dragging: bool,
    /// Transient drag-destination state (for example a drop zone or kanban column).
    #[serde(default, skip_serializing_if = "is_false")]
    pub drop_target: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl Default for NodeState {
    fn default() -> Self {
        Self {
            enabled: true,
            focused: false,
            selected: false,
            checked: None,
            expanded: None,
            required: false,
            read_only: false,
            busy: false,
            invalid: None,
            hovered: false,
            pressed: false,
            dragging: false,
            drop_target: false,
        }
    }
}

/// A semantic node: the single source of truth for accessibility, tests and agents.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: String,
    pub role: Role,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// First-class style overrides resolved through the active theme.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<crate::style::NodeStyle>,
    /// Component variant name (for example `primary`, `outlined`, `ghost`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    /// Component size name (`xs`, `sm`, `md`, `lg`, ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
    pub state: NodeState,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<Action>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<Node>,
    pub origin: Origin,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
}

impl Node {
    pub fn new(id: impl Into<String>, role: Role, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            role,
            label: label.into(),
            value: None,
            description: None,
            style: None,
            variant: None,
            size: None,
            state: NodeState::default(),
            actions: Vec::new(),
            children: Vec::new(),
            origin: Origin::default(),
            source: None,
        }
    }

    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.value = Some(value.into());
        self
    }

    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn with_state(mut self, state: NodeState) -> Self {
        self.state = state;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.state.enabled = enabled;
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.state.selected = selected;
        self
    }

    pub fn expanded(mut self, expanded: bool) -> Self {
        self.state.expanded = Some(expanded);
        self
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.state.checked = Some(checked);
        self
    }

    pub fn required(mut self, required: bool) -> Self {
        self.state.required = required;
        self
    }

    pub fn invalid(mut self, message: Option<String>) -> Self {
        self.state.invalid = message;
        self
    }

    pub fn busy(mut self, busy: bool) -> Self {
        self.state.busy = busy;
        self
    }

    /// Sets the transient pointer-hover semantic state.
    pub fn hovered(mut self, hovered: bool) -> Self {
        self.state.hovered = hovered;
        self
    }

    /// Sets the transient pressed semantic state.
    pub fn pressed(mut self, pressed: bool) -> Self {
        self.state.pressed = pressed;
        self
    }

    /// Sets the transient drag-source semantic state.
    pub fn dragging(mut self, dragging: bool) -> Self {
        self.state.dragging = dragging;
        self
    }

    /// Sets the transient drop-target semantic state.
    pub fn drop_target(mut self, drop_target: bool) -> Self {
        self.state.drop_target = drop_target;
        self
    }

    pub fn action(mut self, action: Action) -> Self {
        if !self.actions.contains(&action) {
            self.actions.push(action);
        }
        self
    }

    pub fn actions(mut self, actions: &[Action]) -> Self {
        for action in actions {
            if !self.actions.contains(action) {
                self.actions.push(*action);
            }
        }
        self
    }

    pub fn child(mut self, child: Node) -> Self {
        self.children.push(child);
        self
    }

    pub fn children(mut self, children: Vec<Node>) -> Self {
        self.children = children;
        self
    }

    pub fn origin(mut self, origin: Origin) -> Self {
        self.origin = origin;
        self
    }

    pub fn source(mut self, spec_pointer: impl Into<String>) -> Self {
        self.source = Some(Source::spec(spec_pointer));
        self
    }

    pub fn actions_str(&self) -> Vec<&'static str> {
        self.actions.iter().map(|a| a.as_str()).collect()
    }

    pub fn find(&self, id: &str) -> Option<&Node> {
        if self.id == id {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.find(id))
    }

    pub fn flatten(&self) -> Vec<(&Node, usize)> {
        let mut out = Vec::new();
        self.flatten_into(0, &mut out);
        out
    }

    fn flatten_into<'a>(&'a self, depth: usize, out: &mut Vec<(&'a Node, usize)>) {
        out.push((self, depth));
        for child in &self.children {
            child.flatten_into(depth + 1, out);
        }
    }

    /// A shallow copy without children, used for node-level diffing.
    pub fn without_children(&self) -> Node {
        let mut copy = self.clone();
        copy.children.clear();
        copy
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SemanticTree {
    pub root: Node,
}

impl SemanticTree {
    pub fn new(root: Node) -> Self {
        Self { root }
    }

    pub fn to_json(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    pub fn find(&self, id: &str) -> Option<&Node> {
        self.root.find(id)
    }

    pub fn flatten(&self) -> Vec<(&Node, usize)> {
        self.root.flatten()
    }

    /// Flat semantic node with its depth, used by `tree` queries.
    pub fn flat_json(&self, node: &Node, depth: usize) -> Value {
        let mut map = serde_json::Map::new();
        map.insert("depth".into(), Value::from(depth));
        if let Value::Object(fields) = serde_json::to_value(node).unwrap_or(Value::Null) {
            for (k, v) in fields {
                map.insert(k, v);
            }
        }
        Value::Object(map)
    }
}
