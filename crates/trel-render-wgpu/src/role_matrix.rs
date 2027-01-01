//! 94-role parity inventory.
//!
//! This module is the single machine-readable checklist for the 94-role parity
//! plan. Every `Role::ALL` entry must appear exactly once, with its wave,
//! implementation status, dedicated-visual marker and interaction/placeholder
//! boundary documented. Tests fail if a future role is added without an entry.
//!
//! `interactive` is intentionally conservative: it is true only when the role
//! itself has implemented pointer/keyboard/scroll/overlay/editing handling in
//! the shared input pipeline (or emits declared semantic actions), not when a
//! feature is only planned or delegated to a host popup.

use trel_core::Role;

/// Delivery wave from `docs/WGPU_94_ROLE_PARITY_PLAN.md`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RoleWave {
    /// Core layout, shell, text and baseline controls (49, including `Row`).
    Core,
    /// Overlays, menus and feedback surfaces (12).
    Overlay,
    /// Forms and pickers (13).
    Form,
    /// Data display and rich content (16; `Row` lives in Core with table-row mode).
    Data,
    /// Explicit safe placeholders / embedded surfaces (4).
    Placeholder,
}

impl RoleWave {
    pub const ALL: [RoleWave; 5] = [
        RoleWave::Core,
        RoleWave::Overlay,
        RoleWave::Form,
        RoleWave::Data,
        RoleWave::Placeholder,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            RoleWave::Core => "core",
            RoleWave::Overlay => "overlay",
            RoleWave::Form => "form",
            RoleWave::Data => "data",
            RoleWave::Placeholder => "placeholder",
        }
    }
}

/// Implementation disposition for one role.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RoleStatus {
    /// Has a dedicated native scene/behavior implementation (or is a layout
    /// primitive whose behavior is the layout itself).
    Implemented,
    /// Explicit safe placeholder with documented boundary instead of claiming
    /// real embedded/web/media behavior.
    Placeholder,
}

/// One row in the 94-role parity matrix.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoleParity {
    pub role: Role,
    pub wave: RoleWave,
    pub status: RoleStatus,
    /// Dedicated scene anatomy, layout primitive, or explicit placeholder
    /// rendering exists (not a generic box/text fallback).
    pub dedicated_visual: bool,
    /// Has keyboard/pointer/editing/overlay interaction handling or emits
    /// semantic actions through the shared input/layout pipeline.
    pub interactive: bool,
    /// Table-row semantics supported in addition to ordinary layout-row mode.
    pub table_row_mode: bool,
    /// Safe placeholder with no network/auto-play/browser execution.
    pub safe_placeholder: bool,
    /// Short human-readable boundary/behavior note.
    pub notes: &'static str,
}

const fn row(role: Role, wave: RoleWave, interactive: bool, notes: &'static str) -> RoleParity {
    RoleParity {
        role,
        wave,
        status: RoleStatus::Implemented,
        dedicated_visual: true,
        interactive,
        table_row_mode: false,
        safe_placeholder: false,
        notes,
    }
}

const fn table_row(
    role: Role,
    wave: RoleWave,
    interactive: bool,
    notes: &'static str,
) -> RoleParity {
    RoleParity {
        table_row_mode: true,
        ..row(role, wave, interactive, notes)
    }
}

const fn placeholder(role: Role, wave: RoleWave, notes: &'static str) -> RoleParity {
    RoleParity {
        role,
        wave,
        status: RoleStatus::Placeholder,
        dedicated_visual: true,
        interactive: false,
        table_row_mode: false,
        safe_placeholder: true,
        notes,
    }
}

/// Returns the parity row for one semantic role.
pub fn role_parity(role: Role) -> RoleParity {
    use Role::*;
    match role {
        // ---- Wave 0: core layout/shell/text/controls (48) -------------------
        Window => row(
            Window,
            RoleWave::Core,
            false,
            "full-window root shell and canvas",
        ),
        Screen => row(
            Screen,
            RoleWave::Core,
            false,
            "padded screen content region",
        ),
        Scaffold => row(
            Scaffold,
            RoleWave::Core,
            false,
            "full-window scaffold/sidebar shell",
        ),
        Stack => row(
            Stack,
            RoleWave::Core,
            false,
            "vertical flex stack/layout primitive",
        ),
        Positioned => row(
            Positioned,
            RoleWave::Core,
            false,
            "absolute/alignment positioned child",
        ),
        Grid => row(
            Grid,
            RoleWave::Core,
            true,
            "equal-column grid layout primitive; wheel scroll when overflowing",
        ),
        Wrap => row(
            Wrap,
            RoleWave::Core,
            false,
            "wrapping flex layout primitive",
        ),
        Padding => row(
            Padding,
            RoleWave::Core,
            false,
            "padding container layout primitive",
        ),
        Spacer => row(Spacer, RoleWave::Core, false, "flexible empty space"),
        Scroll => row(
            Scroll,
            RoleWave::Core,
            true,
            "clipped vertical/horizontal scroll viewport; wheel and PageUp/Down",
        ),
        Separator => row(
            Separator,
            RoleWave::Core,
            false,
            "hairline horizontal/vertical rule",
        ),
        Heading => row(Heading, RoleWave::Core, false, "display typography heading"),
        Text => row(
            Text,
            RoleWave::Core,
            false,
            "body text with wrapping/truncation",
        ),
        Status => row(
            Status,
            RoleWave::Core,
            false,
            "muted inline status/feedback text",
        ),
        Button => row(
            Button,
            RoleWave::Core,
            true,
            "variants/sizes/states; focus and declared activation",
        ),
        IconButton => row(
            IconButton,
            RoleWave::Core,
            true,
            "fixed square icon button with SVG icon; focus/declared activation",
        ),
        Icon => row(
            Icon,
            RoleWave::Core,
            false,
            "SVG icon renderer with fallback",
        ),
        TextInput => row(
            TextInput,
            RoleWave::Core,
            true,
            "single-line editor, selection, IME, clipboard via declared SetText",
        ),
        Textarea => row(
            Textarea,
            RoleWave::Core,
            true,
            "multiline editor with internal scroll, selection and IME",
        ),
        Search => row(
            Search,
            RoleWave::Core,
            true,
            "full-width search editor with selection/IME (no built-in leading icon)",
        ),
        NumberInput => row(
            NumberInput,
            RoleWave::Core,
            true,
            "numeric single-line editor; host steppers via declared actions",
        ),
        Checkbox => row(
            Checkbox,
            RoleWave::Core,
            true,
            "box + check mark; focus and declared toggle action (host owns checked)",
        ),
        Radio => row(
            Radio,
            RoleWave::Core,
            true,
            "radio ring + dot; group arrow navigation and declared action",
        ),
        Switch => row(
            Switch,
            RoleWave::Core,
            true,
            "track + thumb; focus and declared toggle action (host owns checked)",
        ),
        Slider => row(
            Slider,
            RoleWave::Core,
            true,
            "track + thumb, value percent; arrow keys emit declared SetValue",
        ),
        Progress => row(
            Progress,
            RoleWave::Core,
            false,
            "linear determinate/indeterminate fill",
        ),
        Spinner => row(Spinner, RoleWave::Core, false, "circular loader icon"),
        RefreshIndicator => row(
            RefreshIndicator,
            RoleWave::Core,
            false,
            "refresh/loading indicator icon",
        ),
        Skeleton => row(
            Skeleton,
            RoleWave::Core,
            false,
            "rounded loading placeholder surface",
        ),
        Row => table_row(
            Row,
            RoleWave::Core,
            true,
            "flex layout row plus table-row styling/selection; focus/declared actions",
        ),
        Card => row(
            Card,
            RoleWave::Core,
            false,
            "surface, border, radius, shadow and title",
        ),
        List => row(
            List,
            RoleWave::Core,
            true,
            "virtualizable column list with wheel scroll, clipping and child actions",
        ),
        ListItem => row(
            ListItem,
            RoleWave::Core,
            true,
            "row item with hover/selected states; focus and declared actions",
        ),
        TabList => row(
            TabList,
            RoleWave::Core,
            true,
            "tab strip shell; focused tabs handle arrow/Home/End selection",
        ),
        Tab => row(
            Tab,
            RoleWave::Core,
            true,
            "tab item with selected indicator; Enter/Space emit declared action",
        ),
        TabPanel => row(
            TabPanel,
            RoleWave::Core,
            true,
            "tab content panel container; wheel scroll when overflowing",
        ),
        Badge => row(
            Badge,
            RoleWave::Core,
            false,
            "pill badge with optional status dot",
        ),
        Tag => row(Tag, RoleWave::Core, false, "compact tag/label chip"),
        Chip => row(
            Chip,
            RoleWave::Core,
            true,
            "interactive chip with selected state; focus and declared action",
        ),
        Avatar => row(
            Avatar,
            RoleWave::Core,
            false,
            "circular initials/status-dot/placeholder",
        ),
        Toolbar => row(Toolbar, RoleWave::Core, false, "horizontal toolbar shell"),
        AppBar => row(AppBar, RoleWave::Core, false, "top application bar shell"),
        NavigationBar => row(NavigationBar, RoleWave::Core, false, "navigation bar shell"),
        NavigationRail => row(
            NavigationRail,
            RoleWave::Core,
            false,
            "compact side navigation rail",
        ),
        NavigationDrawer => row(
            NavigationDrawer,
            RoleWave::Core,
            false,
            "side navigation drawer shell",
        ),
        Banner => row(Banner, RoleWave::Core, false, "inline alert/banner surface"),
        Empty => row(
            Empty,
            RoleWave::Core,
            false,
            "empty-state illustration/text block with child actions",
        ),
        ExpansionTile => row(
            ExpansionTile,
            RoleWave::Core,
            true,
            "collapsible header/body; arrow/Enter/Space emit declared action",
        ),
        Combobox => row(
            Combobox,
            RoleWave::Core,
            true,
            "select trigger + chevron; focus/activation and child option navigation via declared actions (host supplies popup)",
        ),

        // ---- Wave 1: overlays and feedback (12) -----------------------------
        Dialog => row(
            Dialog,
            RoleWave::Overlay,
            true,
            "centered modal/scrim/focus trap; Escape/outside dismiss emits declared Close",
        ),
        ConfirmDialog => row(
            ConfirmDialog,
            RoleWave::Overlay,
            true,
            "destructive modal confirmation with focus trap and dismiss",
        ),
        Drawer => row(
            Drawer,
            RoleWave::Overlay,
            true,
            "left/right edge panel with scrim, focus trap and dismiss",
        ),
        BottomSheet => row(
            BottomSheet,
            RoleWave::Overlay,
            true,
            "bottom sheet with scrim, max height, focus trap and dismiss",
        ),
        Toast => row(
            Toast,
            RoleWave::Overlay,
            true,
            "transient notification with status dot; Escape/outside dismiss",
        ),
        Popover => row(
            Popover,
            RoleWave::Overlay,
            true,
            "anchored popover with flip/clamp and Escape/outside dismiss (host controls visibility)",
        ),
        HoverCard => row(
            HoverCard,
            RoleWave::Overlay,
            true,
            "anchored card; host controls visibility, Escape/outside dismiss (no hover delay timer)",
        ),
        PopupMenu => row(
            PopupMenu,
            RoleWave::Overlay,
            true,
            "keyboard-navigable menu list over child actions (host supplies open/position)",
        ),
        ContextMenu => row(
            ContextMenu,
            RoleWave::Overlay,
            true,
            "menu list with option navigation over child actions; host supplies open/position (no right-click synthesis)",
        ),
        CommandPalette => row(
            CommandPalette,
            RoleWave::Overlay,
            true,
            "command overlay shell with search child and option navigation (host filters items)",
        ),
        LoadingOverlay => row(
            LoadingOverlay,
            RoleWave::Overlay,
            false,
            "blocking scrim + spinner + label; not dismissable",
        ),
        Tooltip => row(
            Tooltip,
            RoleWave::Overlay,
            true,
            "anchored hint overlay shown on trigger hover/focus (host-driven visibility, no built-in delay timer)",
        ),

        // ---- Wave 2: forms and pickers (13) ---------------------------------
        Form => row(
            Form,
            RoleWave::Form,
            false,
            "form layout/validation container around child controls",
        ),
        FormField => row(
            FormField,
            RoleWave::Form,
            false,
            "label/hint/error/required field chrome; focus/edit handled by child controls",
        ),
        MultiSelect => row(
            MultiSelect,
            RoleWave::Form,
            true,
            "multi-value chips/trigger; focus/activation and child option navigation via declared actions (host supplies popup)",
        ),
        DatePicker => row(
            DatePicker,
            RoleWave::Form,
            true,
            "date field with icon/chevron; focus + Enter/Space/Down emit declared action (host supplies calendar popup)",
        ),
        TimePicker => row(
            TimePicker,
            RoleWave::Form,
            true,
            "time field with icon/chevron; focus + Enter/Space/Down emit declared action (host supplies time popup)",
        ),
        ColorPicker => row(
            ColorPicker,
            RoleWave::Form,
            true,
            "swatch field with hex display; focus + Enter/Space/Down emit declared action (host supplies palette popup)",
        ),
        TagInput => row(
            TagInput,
            RoleWave::Form,
            true,
            "editable chip/tag input with selection/IME and declared SetText",
        ),
        MaskedInput => row(
            MaskedInput,
            RoleWave::Form,
            true,
            "masked single-line editor with selection/IME and declared SetText",
        ),
        OtpInput => row(
            OtpInput,
            RoleWave::Form,
            true,
            "segmented one-time-code boxes; editing and arrows via declared SetValue/SetText",
        ),
        Rating => row(
            Rating,
            RoleWave::Form,
            true,
            "star rating; arrow keys emit declared SetValue (host owns value)",
        ),
        SegmentedButton => row(
            SegmentedButton,
            RoleWave::Form,
            true,
            "segmented control with child Button actions (no built-in roving focus)",
        ),
        Calendar => row(
            Calendar,
            RoleWave::Form,
            true,
            "month grid; arrows/PageUp/PageDown/Home/End emit declared SetValue/Select/Click ISO dates",
        ),
        Upload => row(
            Upload,
            RoleWave::Form,
            true,
            "dashed dropzone; focus/click + FileDropped emits declared Drag/Click action with path (no network upload transport)",
        ),

        // ---- Wave 3: data and rich content (17) -----------------------------
        Table => table_row(
            Table,
            RoleWave::Data,
            true,
            "table shell, virtual rows, header, child selection/actions",
        ),
        ColumnHeader => table_row(
            ColumnHeader,
            RoleWave::Data,
            true,
            "header cell with sorting/alignment; focus and declared activation",
        ),
        Cell => row(
            Cell,
            RoleWave::Data,
            true,
            "aligned table/content cell with focus and declared actions",
        ),
        TreeView => row(
            TreeView,
            RoleWave::Data,
            true,
            "hierarchical tree; arrows move rows/emit expand actions, Enter activates (no type-ahead)",
        ),
        Timeline => row(
            Timeline,
            RoleWave::Data,
            true,
            "rail/dots/events timeline layout; wheel scroll when overflowing",
        ),
        Carousel => row(
            Carousel,
            RoleWave::Data,
            true,
            "slide viewport with controls/indicators; arrow/Home/End emit declared SetValue/action (no autoplay)",
        ),
        Statistic => row(
            Statistic,
            RoleWave::Data,
            false,
            "metric value/unit/trend presentation",
        ),
        Heatmap => row(
            Heatmap,
            RoleWave::Data,
            false,
            "grid heatmap color cells/legend",
        ),
        Chart => row(
            Chart,
            RoleWave::Data,
            false,
            "bar/line/pie/donut chart primitives and axes",
        ),
        CodeViewer => row(
            CodeViewer,
            RoleWave::Data,
            true,
            "monospace code, gutter, diff/highlight; internal wheel scroll when overflowing",
        ),
        RichText => row(
            RichText,
            RoleWave::Data,
            true,
            "Markdown subset rich block rendering; internal wheel scroll when overflowing",
        ),
        Image => row(
            Image,
            RoleWave::Data,
            false,
            "local allowlisted image fit/placeholder (requires allow_local_images + asset_root)",
        ),
        Scrollbar => row(
            Scrollbar,
            RoleWave::Data,
            true,
            "track/thumb; pointer drag and track click map to ancestor scroll offset",
        ),
        Breadcrumb => row(
            Breadcrumb,
            RoleWave::Data,
            true,
            "trail with separators/current item; focus and activation via child declared actions",
        ),
        Pagination => row(
            Pagination,
            RoleWave::Data,
            true,
            "page buttons/prev-next/ellipsis; focus and activation via declared action",
        ),
        Stepper => row(
            Stepper,
            RoleWave::Data,
            true,
            "step indicators/connectors/current state; child activation only via declared actions (no built-in step navigation)",
        ),

        // ---- Wave 4: placeholders / embedded (4) ----------------------------
        Map => placeholder(
            Map,
            RoleWave::Placeholder,
            "static offline map placeholder, no network",
        ),
        WebView => placeholder(
            WebView,
            RoleWave::Placeholder,
            "safe WebView placeholder, no embedded browser",
        ),
        Video => placeholder(
            Video,
            RoleWave::Placeholder,
            "poster/play placeholder, no decode/autoplay/network",
        ),
        Canvas => placeholder(
            Canvas,
            RoleWave::Placeholder,
            "custom path/canvas commands with placeholder grid; host draw callbacks not wired",
        ),
    }
}

/// Returns all 94 rows in `Role::ALL` order.
pub fn all_role_parity() -> Vec<RoleParity> {
    Role::ALL.iter().map(|role| role_parity(*role)).collect()
}

/// Returns true when the matrix covers every `Role::ALL` entry exactly once.
pub fn role_matrix_complete() -> bool {
    let rows = all_role_parity();
    rows.len() == Role::ALL.len()
        && rows
            .iter()
            .zip(Role::ALL.iter())
            .all(|(row, role)| row.role == *role)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn matrix_covers_all_94_roles_exactly_once() {
        assert_eq!(Role::ALL.len(), 94);
        assert!(role_matrix_complete());
        let rows = all_role_parity();
        assert_eq!(rows.len(), 94);
        let mut counts: BTreeMap<RoleWave, usize> = BTreeMap::new();
        for row in &rows {
            *counts.entry(row.wave).or_default() += 1;
        }
        assert_eq!(counts.get(&RoleWave::Core), Some(&49));
        assert_eq!(counts.get(&RoleWave::Overlay), Some(&12));
        assert_eq!(counts.get(&RoleWave::Form), Some(&13));
        assert_eq!(counts.get(&RoleWave::Data), Some(&16));
        assert_eq!(counts.get(&RoleWave::Placeholder), Some(&4));
        assert!(rows.iter().all(|row| row.dedicated_visual));
        assert!(rows.iter().all(|row| !row.notes.is_empty()));
    }

    #[test]
    fn placeholders_are_explicit_and_safe() {
        let placeholders: Vec<Role> = all_role_parity()
            .into_iter()
            .filter(|row| row.status == RoleStatus::Placeholder)
            .map(|row| row.role)
            .collect();
        assert_eq!(
            placeholders,
            vec![Role::Map, Role::WebView, Role::Video, Role::Canvas]
        );
        for row in all_role_parity()
            .into_iter()
            .filter(|row| row.status == RoleStatus::Placeholder)
        {
            assert!(row.safe_placeholder);
            assert!(row.dedicated_visual);
            assert!(!row.interactive);
        }
    }

    #[test]
    fn row_exposes_table_row_mode() {
        assert!(role_parity(Role::Row).table_row_mode);
        assert!(role_parity(Role::Table).table_row_mode);
        assert!(role_parity(Role::ColumnHeader).table_row_mode);
        assert!(!role_parity(Role::Stack).table_row_mode);
    }

    #[test]
    fn interactive_flags_match_implemented_boundaries() {
        // Implemented interactions that must remain advertised.
        for role in [
            Role::Scrollbar,
            Role::Calendar,
            Role::TreeView,
            Role::Carousel,
            Role::DatePicker,
            Role::TimePicker,
            Role::ColorPicker,
            Role::Upload,
            Role::Pagination,
            Role::Breadcrumb,
            Role::Stepper,
            Role::ColumnHeader,
            Role::Cell,
            Role::Chip,
            Role::CodeViewer,
            Role::RichText,
            Role::Grid,
            Role::TabPanel,
            Role::Timeline,
            Role::Scroll,
            Role::List,
            Role::TabList,
            Role::ExpansionTile,
            Role::Combobox,
            Role::MultiSelect,
            Role::Dialog,
            Role::ConfirmDialog,
            Role::Drawer,
            Role::BottomSheet,
            Role::Toast,
            Role::Popover,
            Role::HoverCard,
            Role::PopupMenu,
            Role::ContextMenu,
            Role::CommandPalette,
            Role::Tooltip,
        ] {
            assert!(
                role_parity(role).interactive,
                "{} should be marked interactive",
                role.as_str()
            );
        }
        // Roles that only render chrome / static content must not claim it.
        for role in [
            Role::Window,
            Role::Screen,
            Role::Form,
            Role::FormField,
            Role::Card,
            Role::Tag,
            Role::Badge,
            Role::Chart,
            Role::Heatmap,
            Role::Statistic,
            Role::LoadingOverlay,
            Role::Map,
            Role::WebView,
            Role::Video,
            Role::Canvas,
        ] {
            assert!(
                !role_parity(role).interactive,
                "{} should not be marked interactive",
                role.as_str()
            );
        }

        // Stale overclaims from earlier drafts must stay removed, while the
        // real implemented capabilities stay documented.
        let notes = |role| role_parity(role).notes;
        assert!(notes(Role::Scrollbar).contains("drag"));
        assert!(notes(Role::Scrollbar).contains("track click"));
        assert!(notes(Role::Calendar).contains("PageDown"));
        assert!(notes(Role::TreeView).contains("no type-ahead"));
        assert!(notes(Role::Carousel).contains("no autoplay"));
        assert!(notes(Role::Upload).contains("FileDropped"));
        assert!(notes(Role::Upload).contains("no network upload transport"));
        assert!(notes(Role::DatePicker).contains("declared action"));
        assert!(notes(Role::DatePicker).contains("host supplies"));
        assert!(notes(Role::TimePicker).contains("host supplies"));
        assert!(notes(Role::ColorPicker).contains("host supplies"));
        assert!(notes(Role::Combobox).contains("host supplies popup"));
        assert!(notes(Role::Stepper).contains("declared actions"));
        assert!(notes(Role::Stepper).contains("no built-in step navigation"));
        assert!(notes(Role::Tooltip).contains("no built-in delay timer"));
        assert!(notes(Role::Canvas).contains("host draw callbacks not wired"));
        assert!(!notes(Role::DatePicker).contains("calendar overlay"));
        assert!(!notes(Role::TimePicker).contains("time list overlay"));
        assert!(!notes(Role::ColorPicker).contains("palette/hex editing"));
        assert!(!notes(Role::ContextMenu).contains("right-click/keyboard"));
    }
}
