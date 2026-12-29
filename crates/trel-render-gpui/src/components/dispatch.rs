//! Role dispatch table for the GPUI renderer.
//!
//! Every Trel [`Role`] maps to exactly one [`RenderKind`]. Roles that are not
//! implemented natively map to [`RenderKind::Fallback`], which renders a plain
//! generic container. [`SUPPORTED_ROLES`] is the public support matrix.

use trel_core::Role;

/// The native renderer selected for a semantic node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RenderKind {
    Window,
    Screen,
    Toolbar,
    Row,
    Stack,
    Grid,
    Wrap,
    Padding,
    Spacer,
    Scroll,
    Separator,
    Text,
    Heading,
    Status,
    Button,
    IconButton,
    TextInput,
    Textarea,
    Checkbox,
    Radio,
    Switch,
    Tag,
    Avatar,
    Progress,
    Spinner,
    Skeleton,
    Card,
    Badge,
    Icon,
    Image,
    List,
    ListItem,
    Dialog,
    Drawer,
    BottomSheet,
    ConfirmDialog,
    CommandPalette,
    Toast,
    Tooltip,
    PopupMenu,
    ContextMenu,
    Popover,
    HoverCard,
    TabList,
    Tab,
    TabPanel,
    Combobox,
    Form,
    FormField,
    Banner,
    Empty,
    RichText,
    CodeViewer,
    Table,
    ColumnHeader,
    Cell,
    Slider,
    Search,
    MultiSelect,
    SegmentedButton,
    DatePicker,
    TimePicker,
    Pagination,
    /// Graceful generic container for roles without a native renderer yet.
    Fallback,
}

/// Core roles rendered natively in T0.
pub const SUPPORTED_ROLES: &[Role] = &[
    Role::Window,
    Role::Screen,
    Role::Toolbar,
    Role::Row,
    Role::Stack,
    Role::Grid,
    Role::Wrap,
    Role::Padding,
    Role::Spacer,
    Role::Scroll,
    Role::Separator,
    Role::Text,
    Role::Heading,
    Role::Status,
    Role::Button,
    Role::IconButton,
    Role::TextInput,
    Role::Textarea,
    Role::Checkbox,
    Role::Radio,
    Role::Switch,
    Role::Tag,
    Role::Avatar,
    Role::Progress,
    Role::Spinner,
    Role::Skeleton,
    Role::Card,
    Role::Badge,
    Role::Icon,
    Role::Image,
    Role::List,
    Role::ListItem,
    Role::Dialog,
    Role::Drawer,
    Role::BottomSheet,
    Role::ConfirmDialog,
    Role::CommandPalette,
    Role::Toast,
    Role::Tooltip,
    Role::PopupMenu,
    Role::ContextMenu,
    Role::Popover,
    Role::HoverCard,
    Role::TabList,
    Role::Tab,
    Role::TabPanel,
    Role::Combobox,
    Role::Form,
    Role::FormField,
    Role::Banner,
    Role::Empty,
    Role::RichText,
    Role::CodeViewer,
    Role::Table,
    Role::ColumnHeader,
    Role::Cell,
    Role::Slider,
    Role::Search,
    Role::MultiSelect,
    Role::SegmentedButton,
    Role::DatePicker,
    Role::TimePicker,
    Role::Pagination,
];

impl RenderKind {
    /// Maps a semantic role to its native renderer (or [`RenderKind::Fallback`]).
    pub fn for_role(role: Role) -> Self {
        match role {
            Role::Window => RenderKind::Window,
            Role::Screen => RenderKind::Screen,
            Role::Toolbar => RenderKind::Toolbar,
            Role::Row => RenderKind::Row,
            Role::Stack => RenderKind::Stack,
            Role::Grid => RenderKind::Grid,
            Role::Wrap => RenderKind::Wrap,
            Role::Padding => RenderKind::Padding,
            Role::Spacer => RenderKind::Spacer,
            Role::Scroll => RenderKind::Scroll,
            Role::Separator => RenderKind::Separator,
            Role::Text => RenderKind::Text,
            Role::Heading => RenderKind::Heading,
            Role::Status => RenderKind::Status,
            Role::Button => RenderKind::Button,
            Role::IconButton => RenderKind::IconButton,
            Role::TextInput => RenderKind::TextInput,
            Role::Textarea => RenderKind::Textarea,
            Role::Checkbox => RenderKind::Checkbox,
            Role::Radio => RenderKind::Radio,
            Role::Switch => RenderKind::Switch,
            Role::Tag => RenderKind::Tag,
            Role::Avatar => RenderKind::Avatar,
            Role::Progress => RenderKind::Progress,
            Role::Spinner => RenderKind::Spinner,
            Role::Skeleton => RenderKind::Skeleton,
            Role::Card => RenderKind::Card,
            Role::Badge => RenderKind::Badge,
            Role::Icon => RenderKind::Icon,
            Role::Image => RenderKind::Image,
            Role::List => RenderKind::List,
            Role::ListItem => RenderKind::ListItem,
            Role::Dialog => RenderKind::Dialog,
            Role::Drawer => RenderKind::Drawer,
            Role::BottomSheet => RenderKind::BottomSheet,
            Role::ConfirmDialog => RenderKind::ConfirmDialog,
            Role::CommandPalette => RenderKind::CommandPalette,
            Role::Toast => RenderKind::Toast,
            Role::Tooltip => RenderKind::Tooltip,
            Role::PopupMenu => RenderKind::PopupMenu,
            Role::ContextMenu => RenderKind::ContextMenu,
            Role::Popover => RenderKind::Popover,
            Role::HoverCard => RenderKind::HoverCard,
            Role::TabList => RenderKind::TabList,
            Role::Tab => RenderKind::Tab,
            Role::TabPanel => RenderKind::TabPanel,
            Role::Combobox => RenderKind::Combobox,
            Role::Form => RenderKind::Form,
            Role::FormField => RenderKind::FormField,
            Role::Banner => RenderKind::Banner,
            Role::Empty => RenderKind::Empty,
            Role::RichText => RenderKind::RichText,
            Role::CodeViewer => RenderKind::CodeViewer,
            Role::Table => RenderKind::Table,
            Role::ColumnHeader => RenderKind::ColumnHeader,
            Role::Cell => RenderKind::Cell,
            Role::Slider => RenderKind::Slider,
            Role::Search => RenderKind::Search,
            Role::MultiSelect => RenderKind::MultiSelect,
            Role::SegmentedButton => RenderKind::SegmentedButton,
            Role::DatePicker => RenderKind::DatePicker,
            Role::TimePicker => RenderKind::TimePicker,
            Role::Pagination => RenderKind::Pagination,
            _ => RenderKind::Fallback,
        }
    }

    /// Whether this role has a dedicated native renderer.
    pub fn is_supported(self) -> bool {
        self != RenderKind::Fallback
    }

    /// Stable lowercase name used in diagnostics and tests.
    pub fn name(self) -> &'static str {
        match self {
            RenderKind::Window => "window",
            RenderKind::Screen => "screen",
            RenderKind::Toolbar => "toolbar",
            RenderKind::Row => "row",
            RenderKind::Stack => "stack",
            RenderKind::Grid => "grid",
            RenderKind::Wrap => "wrap",
            RenderKind::Padding => "padding",
            RenderKind::Spacer => "spacer",
            RenderKind::Scroll => "scroll",
            RenderKind::Separator => "separator",
            RenderKind::Text => "text",
            RenderKind::Heading => "heading",
            RenderKind::Status => "status",
            RenderKind::Button => "button",
            RenderKind::IconButton => "icon_button",
            RenderKind::TextInput => "text_input",
            RenderKind::Textarea => "textarea",
            RenderKind::Checkbox => "checkbox",
            RenderKind::Radio => "radio",
            RenderKind::Switch => "switch",
            RenderKind::Tag => "tag",
            RenderKind::Avatar => "avatar",
            RenderKind::Progress => "progress",
            RenderKind::Spinner => "spinner",
            RenderKind::Skeleton => "skeleton",
            RenderKind::Card => "card",
            RenderKind::Badge => "badge",
            RenderKind::Icon => "icon",
            RenderKind::Image => "image",
            RenderKind::List => "list",
            RenderKind::ListItem => "list_item",
            RenderKind::Dialog => "dialog",
            RenderKind::Drawer => "drawer",
            RenderKind::BottomSheet => "bottom_sheet",
            RenderKind::ConfirmDialog => "confirm_dialog",
            RenderKind::CommandPalette => "command_palette",
            RenderKind::Toast => "toast",
            RenderKind::Tooltip => "tooltip",
            RenderKind::PopupMenu => "popup_menu",
            RenderKind::ContextMenu => "context_menu",
            RenderKind::Popover => "popover",
            RenderKind::HoverCard => "hover_card",
            RenderKind::TabList => "tab_list",
            RenderKind::Tab => "tab",
            RenderKind::TabPanel => "tab_panel",
            RenderKind::Combobox => "combobox",
            RenderKind::Form => "form",
            RenderKind::FormField => "form_field",
            RenderKind::Banner => "banner",
            RenderKind::Empty => "empty",
            RenderKind::RichText => "rich_text",
            RenderKind::CodeViewer => "code_viewer",
            RenderKind::Table => "table",
            RenderKind::ColumnHeader => "column_header",
            RenderKind::Cell => "cell",
            RenderKind::Slider => "slider",
            RenderKind::Search => "search",
            RenderKind::MultiSelect => "multi_select",
            RenderKind::SegmentedButton => "segmented_button",
            RenderKind::DatePicker => "date_picker",
            RenderKind::TimePicker => "time_picker",
            RenderKind::Pagination => "pagination",
            RenderKind::Fallback => "fallback",
        }
    }
}

/// Whether `role` has a dedicated native renderer.
pub fn is_supported(role: Role) -> bool {
    RenderKind::for_role(role).is_supported()
}

/// All roles with a dedicated native renderer, in [`Role::ALL`] order.
pub fn supported_roles() -> Vec<Role> {
    Role::ALL
        .into_iter()
        .filter(|role| is_supported(*role))
        .collect()
}

/// All roles that currently use the generic fallback container.
pub fn fallback_roles() -> Vec<Role> {
    Role::ALL
        .into_iter()
        .filter(|role| !is_supported(*role))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn core_roles_are_supported() {
        let required = [
            Role::Window,
            Role::Screen,
            Role::Toolbar,
            Role::Row,
            Role::Stack,
            Role::Grid,
            Role::Wrap,
            Role::Padding,
            Role::Spacer,
            Role::Scroll,
            Role::Separator,
            Role::Text,
            Role::Heading,
            Role::Status,
            Role::Button,
            Role::IconButton,
            Role::TextInput,
            Role::Textarea,
            Role::Checkbox,
            Role::Switch,
            Role::Tag,
            Role::Avatar,
            Role::Progress,
            Role::Spinner,
            Role::Card,
            Role::Badge,
            Role::Icon,
            Role::Image,
            Role::List,
            Role::ListItem,
            Role::Dialog,
            Role::Drawer,
            Role::BottomSheet,
            Role::ConfirmDialog,
            Role::CommandPalette,
            Role::Toast,
            Role::Tooltip,
            Role::PopupMenu,
            Role::ContextMenu,
            Role::Popover,
            Role::HoverCard,
            Role::TabList,
            Role::Tab,
            Role::TabPanel,
            Role::Combobox,
            Role::Form,
            Role::FormField,
            Role::Banner,
            Role::Empty,
            Role::RichText,
            Role::CodeViewer,
            Role::Table,
            Role::ColumnHeader,
            Role::Cell,
            Role::Slider,
            Role::Search,
            Role::MultiSelect,
            Role::SegmentedButton,
            Role::DatePicker,
            Role::TimePicker,
            Role::Pagination,
        ];
        for role in required {
            assert!(
                is_supported(role),
                "{role:?} must have a dedicated native renderer"
            );
            assert_eq!(
                RenderKind::for_role(role).name(),
                role.as_str(),
                "renderer name should match the role string"
            );
        }
        assert_eq!(SUPPORTED_ROLES.len(), 63);
    }

    #[test]
    fn supported_list_matches_dispatch_and_is_unique() {
        let advertised: HashSet<Role> = SUPPORTED_ROLES.iter().copied().collect();
        assert_eq!(advertised.len(), SUPPORTED_ROLES.len());
        for role in SUPPORTED_ROLES {
            assert_eq!(RenderKind::for_role(*role).name(), role.as_str());
            assert!(is_supported(*role));
        }
        let resolved: HashSet<Role> = supported_roles().into_iter().collect();
        assert_eq!(resolved, advertised);
        // Every role maps to either a dedicated renderer or the fallback.
        let mut accounted = 0usize;
        for role in Role::ALL {
            let kind = RenderKind::for_role(role);
            if kind.is_supported() {
                assert!(advertised.contains(&role));
                accounted += 1;
            } else {
                assert_eq!(kind, RenderKind::Fallback);
            }
        }
        assert_eq!(accounted, SUPPORTED_ROLES.len());
        assert_eq!(
            fallback_roles().len(),
            Role::ALL.len() - SUPPORTED_ROLES.len()
        );
    }

    #[test]
    fn unsupported_roles_fall_back_and_are_not_advertised() {
        for role in [
            Role::Map,
            Role::WebView,
            Role::Video,
            Role::Canvas,
            Role::Calendar,
            Role::Chart,
            Role::Upload,
            Role::TreeView,
        ] {
            assert!(!is_supported(role), "{role:?} is not implemented yet");
            assert_eq!(RenderKind::for_role(role), RenderKind::Fallback);
            assert!(!SUPPORTED_ROLES.contains(&role));
        }
        assert!(!RenderKind::Fallback.is_supported());
        assert_eq!(RenderKind::Fallback.name(), "fallback");
    }
}
