//! Renderer functions for the `inputs` component group.

use super::*;
use crate::icons::*;
use crate::util::*;
#[derive(Default)]
pub(crate) struct TextFieldOptions {
    hint: String,
    password: bool,
    clear: bool,
    mono: bool,
    counter: bool,
    max_length: Option<u32>,
    prefix: Option<String>,
    suffix: Option<String>,
}

pub(crate) fn parse_text_field_options(node: &Node) -> TextFieldOptions {
    // Schema-driven parsing: the `TextInput` schema declares the flag and prop keys and
    // treats any remaining bare words (or unknown `key=value` tokens) as free hint text.
    let props = node.parse_props();
    TextFieldOptions {
        hint: props.free_text.clone(),
        password: props.has_flag("password"),
        clear: props.has_flag("clear"),
        mono: props.has_flag("mono"),
        counter: props.has_flag("counter"),
        max_length: props.u32("maxlength"),
        prefix: props
            .prop("prefix")
            .map(|prop| prop.value)
            .filter(|value| !value.is_empty())
            .map(str::to_string),
        suffix: props
            .prop("suffix")
            .map(|prop| prop.value)
            .filter(|value| !value.is_empty())
            .map(str::to_string),
    }
}

pub(crate) fn render_text_field(node: &Node) -> String {
    let id = dom_id(node);
    let label = escape_html(&node.label);
    let value = node.value.clone().unwrap_or_default();
    let invalid = node.state.invalid.clone();
    let options = parse_text_field_options(node);
    let required_mark = if node.state.required {
        r#"<span class="req" aria-hidden="true">*</span>"#
    } else {
        ""
    };
    let hint = if options.hint.is_empty() {
        String::new()
    } else {
        format!(
            r#"<span class="field-hint">{}</span>"#,
            escape_html(&options.hint)
        )
    };
    let placeholder = if options.hint.is_empty() {
        String::new()
    } else {
        format!(r#" placeholder="{}""#, escape_html(&options.hint))
    };
    let invalid_class = if invalid.is_some() { " is-invalid" } else { "" };
    let aria_invalid = if invalid.is_some() {
        r#" aria-invalid="true""#
    } else {
        ""
    };
    let required = if node.state.required { " required" } else { "" };
    let input_type = if options.password { "password" } else { "text" };
    let maxlength_attr = options
        .max_length
        .map(|max| format!(r#" maxlength="{max}""#))
        .unwrap_or_default();
    let counter = if options.counter {
        let max_attr = options
            .max_length
            .map(|max| format!(r#" data-max="{max}""#))
            .unwrap_or_default();
        let total = options
            .max_length
            .map(|max| format!("/{max}"))
            .unwrap_or_default();
        format!(
            r#"<span class="trel-input-count" data-counter-for="{id}"{max_attr}>{}{total}</span>"#,
            value.chars().count()
        )
    } else {
        String::new()
    };
    let prefix = options
        .prefix
        .as_ref()
        .map(|value| format!(r#"<span class="trel-affix">{}</span>"#, escape_html(value)))
        .unwrap_or_default();
    let suffix = options
        .suffix
        .as_ref()
        .map(|value| format!(r#"<span class="trel-affix">{}</span>"#, escape_html(value)))
        .unwrap_or_default();
    let clear = if options.clear && action_declared(node, Action::SetText) {
        format!(
            r#"<button class="trel-input-clear" type="button" data-node="{node_id}" data-trel-action="set-text" data-trel-arg="" aria-label="Clear {label}">{icon}</button>"#,
            icon = icon_svg("x", 13),
            node_id = escape_html(&node.id)
        )
    } else {
        String::new()
    };
    let mut wrap_class = String::from("trel-input-wrap");
    if options.mono {
        wrap_class.push_str(" trel-input-wrap--mono");
    }
    if options.clear {
        wrap_class.push_str(" trel-input-wrap--clear");
    }
    let error = field_error_html(node);
    format!(
        r#"<div class="field"><div class="field-row"><label class="field-label" for="{id}">{label}{required_mark}</label>{hint}{counter}</div><div class="{wrap_class}">{prefix}<input class="input{invalid_class}" id="{id}" type="{input_type}" value="{value}"{placeholder}{maxlength_attr}{required}{aria_invalid}{disabled} autocomplete="off" spellcheck="false" data-node="{node_id}"{action_attr}>{suffix}{clear}</div>{error}</div>"#,
        value = escape_html(&value),
        node_id = escape_html(&node.id),
        disabled = control_disabled(node),
        action_attr = declared_action_attr(node, Action::SetText)
    )
}

pub(crate) fn render_dialog_select(node: &Node) -> String {
    let id = dom_id(node);
    let label = escape_html(&node.label);
    let value = node.value.clone().unwrap_or_default();
    let invalid = node.state.invalid.clone();
    let hint = node
        .description
        .clone()
        .map(|d| format!(r#"<span class="field-hint">{}</span>"#, escape_html(&d)))
        .unwrap_or_default();
    let options_attr = node
        .description
        .clone()
        .map(|d| {
            format!(
                r#" title="{}" data-options="{}""#,
                escape_html(&d),
                escape_html(&d)
            )
        })
        .unwrap_or_default();
    let invalid_class = if invalid.is_some() { " is-invalid" } else { "" };
    let aria_invalid = if invalid.is_some() {
        r#" aria-invalid="true""#
    } else {
        ""
    };
    let error = invalid
        .map(|message| {
            format!(
                r#"<div class="field-error" role="alert"><span class="err-mark" aria-hidden="true"></span><span>{}</span></div>"#,
                escape_html(&message)
            )
        })
        .unwrap_or_default();
    format!(
        r#"<div class="field"><div class="field-row"><span class="field-label" id="{id}-label">{label}</span>{hint}</div><button class="select{invalid_class}" type="button" aria-labelledby="{id}-label"{aria_invalid}{action_attr}{disabled} data-node="{node_id}"{options_attr}><span class="select-value">{value}</span>{CHEVRON_SVG}</button>{error}</div>"#,
        value = escape_html(&value),
        node_id = escape_html(&node.id),
        action_attr = preferred_action_attr(node, &[Action::SetValue, Action::Click]),
        disabled = control_disabled(node)
    )
}

pub(crate) fn render_dialog_checkbox(node: &Node) -> String {
    let id = dom_id(node);
    let checked = node.state.checked.unwrap_or(false);
    let mut classes = String::from("checkbox");
    if checked {
        classes.push_str(" is-checked");
    }
    let check = if checked { CHECK_SVG } else { "" };
    let invalid = node.state.invalid.clone();
    let error = invalid
        .map(|message| {
            format!(
                r#"<div class="field-error" role="alert"><span class="err-mark" aria-hidden="true"></span><span>{}</span></div>"#,
                escape_html(&message)
            )
        })
        .unwrap_or_default();
    format!(
        r#"<div class="field"><div class="field-row"><button class="{classes}" type="button" role="checkbox" aria-checked="{checked}" aria-labelledby="{id}-label"{action_attr} data-node="{node_id}"{disabled}>{check}</button><span class="field-label" id="{id}-label">{label}</span></div>{error}</div>"#,
        label = escape_html(&node.label),
        node_id = escape_html(&node.id),
        action_attr = declared_action_attr(node, Action::Click),
        disabled = control_disabled(node)
    )
}

pub(crate) fn render_textarea_field(node: &Node) -> String {
    let id = dom_id(node);
    let label = escape_html(&node.label);
    let value = node.value.clone().unwrap_or_default();
    let invalid = node.state.invalid.clone();
    let required_mark = if node.state.required {
        r#"<span class="req" aria-hidden="true">*</span>"#
    } else {
        ""
    };
    let hint = node
        .description
        .clone()
        .map(|d| format!(r#"<span class="field-hint">{}</span>"#, escape_html(&d)))
        .unwrap_or_default();
    let placeholder = node
        .description
        .clone()
        .map(|d| format!(r#" placeholder="{}""#, escape_html(&d)))
        .unwrap_or_default();
    let invalid_class = if invalid.is_some() { " is-invalid" } else { "" };
    let aria_invalid = if invalid.is_some() {
        r#" aria-invalid="true""#
    } else {
        ""
    };
    let required = if node.state.required { " required" } else { "" };
    let disabled = if node.state.enabled { "" } else { " disabled" };
    let error = invalid
        .map(|message| {
            format!(
                r#"<div class="field-error" role="alert"><span class="err-mark" aria-hidden="true"></span><span>{}</span></div>"#,
                escape_html(&message)
            )
        })
        .unwrap_or_default();
    format!(
        r#"<div class="field"><div class="field-row"><label class="field-label" for="{id}">{label}{required_mark}</label>{hint}</div><textarea class="textarea{invalid_class}" id="{id}" rows="4"{placeholder}{required}{disabled}{aria_invalid} spellcheck="false" data-node="{node_id}"{action_attr}>{value}</textarea>{error}</div>"#,
        value = escape_html(&value),
        node_id = escape_html(&node.id),
        action_attr = declared_action_attr(node, Action::SetText)
    )
}

pub(crate) fn render_slider(node: &Node) -> String {
    let tokens = node.parse_props();
    let min = tokens.f64("min").unwrap_or(0.0);
    let mut max = tokens.f64("max").unwrap_or(100.0);
    if max <= min {
        max = min + 1.0;
    }
    let step = tokens
        .f64("step")
        .filter(|value| *value > 0.0)
        .unwrap_or(1.0);
    let value = node
        .value
        .as_deref()
        .and_then(|raw| raw.trim().parse::<f64>().ok())
        .filter(|value| value.is_finite())
        .unwrap_or(min)
        .clamp(min, max);
    let suffix = tokens.prop("suffix").map(|prop| prop.value).unwrap_or("");
    let suffix_escaped = escape_html(suffix);
    let id = dom_id(node);
    let output = format!("{}{suffix_escaped}", fmt_num(value));
    let error = field_error_html(node);
    format!(
        r#"<div class="field trel-slider"><div class="trel-slider-head"><label class="field-label" for="{id}">{label}</label><output class="trel-slider-out" for="{id}" data-slider-out="{node_id}" data-suffix="{suffix_escaped}">{output}</output></div><input class="trel-slider-input" id="{id}" type="range" min="{min}" max="{max}" step="{step}" value="{value}" data-node="{node_id}" data-suffix="{suffix_escaped}"{action_attr}{disabled}>{error}</div>"#,
        label = escape_html(&node.label),
        node_id = escape_html(&node.id),
        min = fmt_num(min),
        max = fmt_num(max),
        step = fmt_num(step),
        value = fmt_num(value),
        action_attr = preferred_action_attr(node, &[Action::SetValue, Action::Click]),
        disabled = control_disabled(node)
    )
}

pub(crate) fn render_number_input(node: &Node) -> String {
    let tokens = node.parse_props();
    let id = dom_id(node);
    let label = escape_html(&node.label);
    let value = escape_html(node.value.as_deref().unwrap_or(""));
    let invalid = node.state.invalid.is_some();
    let invalid_class = if invalid { " is-invalid" } else { "" };
    let aria_invalid = if invalid {
        r#" aria-invalid="true""#
    } else {
        ""
    };
    let required = if node.state.required { " required" } else { "" };
    let required_mark = if node.state.required {
        r#"<span class="req" aria-hidden="true">*</span>"#
    } else {
        ""
    };
    let prefix = tokens
        .prop("prefix")
        .map(|prop| {
            format!(
                r#"<span class="trel-affix">{}</span>"#,
                escape_html(prop.value)
            )
        })
        .unwrap_or_default();
    let suffix = tokens
        .prop("suffix")
        .map(|prop| {
            format!(
                r#"<span class="trel-affix">{}</span>"#,
                escape_html(prop.value)
            )
        })
        .unwrap_or_default();
    let min_attr = tokens
        .f64("min")
        .map(|value| format!(r#" min="{}""#, fmt_num(value)))
        .unwrap_or_default();
    let max_attr = tokens
        .f64("max")
        .map(|value| format!(r#" max="{}""#, fmt_num(value)))
        .unwrap_or_default();
    let step_attr = tokens
        .f64("step")
        .filter(|value| *value > 0.0)
        .map(|value| format!(r#" step="{}""#, fmt_num(value)))
        .unwrap_or_default();
    let error = field_error_html(node);
    format!(
        r#"<div class="field"><div class="field-row"><label class="field-label" for="{id}">{label}{required_mark}</label></div><div class="trel-number-row">{prefix}<input class="input trel-number{invalid_class}" id="{id}" type="number" value="{value}"{min_attr}{max_attr}{step_attr}{required}{aria_invalid}{disabled} data-node="{node_id}"{action_attr}>{suffix}</div>{error}</div>"#,
        node_id = escape_html(&node.id),
        disabled = control_disabled(node),
        action_attr = preferred_action_attr(node, &[Action::SetValue, Action::SetText])
    )
}

pub(crate) fn render_search(node: &Node) -> String {
    let id = dom_id(node);
    let label = escape_html(&node.label);
    let value = escape_html(node.value.as_deref().unwrap_or(""));
    let invalid = node.state.invalid.is_some();
    let invalid_class = if invalid { " is-invalid" } else { "" };
    let aria_invalid = if invalid {
        r#" aria-invalid="true""#
    } else {
        ""
    };
    let required = if node.state.required { " required" } else { "" };
    let required_mark = if node.state.required {
        r#"<span class="req" aria-hidden="true">*</span>"#
    } else {
        ""
    };
    let hint = node
        .description
        .as_ref()
        .map(|d| format!(r#"<span class="field-hint">{}</span>"#, escape_html(d)))
        .unwrap_or_default();
    let placeholder = node
        .description
        .as_ref()
        .map(|d| format!(r#" placeholder="{}""#, escape_html(d)))
        .unwrap_or_default();
    let results = if node.children.is_empty() {
        String::new()
    } else {
        let children: String = node.children.iter().map(render_component).collect();
        format!(
            r#"<div class="trel-search-results" role="listbox" aria-label="{}">{children}</div>"#,
            escape_html(&node.label)
        )
    };
    let error = field_error_html(node);
    format!(
        r#"<div class="field"><div class="field-row"><label class="field-label" for="{id}">{label}{required_mark}</label>{hint}</div><div class="trel-search-wrap"><span class="trel-search-icon" aria-hidden="true">{icon}</span><input class="input trel-search{invalid_class}" id="{id}" type="search" value="{value}"{placeholder}{required}{aria_invalid}{disabled} autocomplete="off" spellcheck="false" data-node="{node_id}"{action_attr}></div>{results}{error}</div>"#,
        icon = icon_svg("search", 16),
        node_id = escape_html(&node.id),
        disabled = control_disabled(node),
        action_attr = declared_action_attr(node, Action::SetText)
    )
}

pub(crate) fn render_multi_select(node: &Node) -> String {
    let id = dom_id(node);
    let label = escape_html(&node.label);
    let hint = node
        .description
        .as_ref()
        .map(|d| format!(r#"<span class="field-hint">{}</span>"#, escape_html(d)))
        .unwrap_or_default();
    let options = if node.children.is_empty() {
        r#"<div class="trel-multiselect-empty">No options</div>"#.to_string()
    } else {
        node.children.iter().map(render_component).collect()
    };
    let error = field_error_html(node);
    let node_id = escape_html(&node.id);
    if node.state.expanded == Some(false) {
        let selected: Vec<&str> = node
            .children
            .iter()
            .filter(|child| child.state.checked == Some(true))
            .map(|child| child.label.as_str())
            .collect();
        let summary = if selected.is_empty() {
            "Select…".to_string()
        } else {
            selected.join(", ")
        };
        let selected_count = selected.len();
        let trigger_action = declared_action_attr(node, Action::Click);
        return format!(
            r#"<div class="field trel-multiselect{disabled_class}" data-trel-multiselect{aria_disabled}><div class="field-row"><span class="field-label" id="{id}-label">{label}</span>{hint}</div><button class="select trel-multiselect-trigger" type="button" id="{id}" data-node="{node_id}"{trigger_action} aria-labelledby="{id}-label" aria-haspopup="listbox" aria-expanded="false" data-selected-count="{selected_count}"{disabled}><span class="select-value">{summary}</span>{CHEVRON_SVG}</button>{error}</div>"#,
            summary = escape_html(&summary),
            disabled = control_disabled(node),
            disabled_class = if node.state.enabled {
                ""
            } else {
                " is-disabled"
            },
            aria_disabled = aria_disabled(node)
        );
    }
    format!(
        r#"<div class="field trel-multiselect{disabled_class}" data-trel-multiselect{aria_disabled}><div class="field-row"><span class="field-label" id="{id}-label">{label}</span>{hint}</div><div class="trel-multiselect-list" role="group" aria-labelledby="{id}-label" data-node="{node_id}">{options}</div>{error}</div>"#,
        disabled_class = if node.state.enabled {
            ""
        } else {
            " is-disabled"
        },
        aria_disabled = aria_disabled(node)
    )
}

pub(crate) fn render_segmented_button(node: &Node) -> String {
    let mut segments = String::new();
    let active = node
        .children
        .iter()
        .position(|child| child.state.selected && child.state.enabled)
        .or_else(|| node.children.iter().position(|child| child.state.enabled))
        .unwrap_or(0);
    for (index, child) in node.children.iter().enumerate() {
        let selected = child.state.selected;
        let classes = if selected {
            "trel-segment is-selected"
        } else {
            "trel-segment"
        };
        let segment_enabled = node.state.enabled;
        let action_attr = if segment_enabled {
            declared_action_attr(child, Action::Click)
        } else {
            String::new()
        };
        let disabled_attr = if segment_enabled {
            control_disabled(child)
        } else {
            " disabled"
        };
        let _ = write!(
            segments,
            r#"<button class="{classes}" type="button"{action_attr} aria-pressed="{selected}" tabindex="{tabindex}" data-node="{id}"{disabled_attr}>{label}</button>"#,
            id = escape_html(&child.id),
            action_attr = action_attr,
            disabled_attr = disabled_attr,
            label = escape_html(&child.label),
            tabindex = if index == active { "0" } else { "-1" }
        );
    }
    format!(
        r#"<div class="trel-segmented" role="group"{aria} data-node="{id}">{segments}</div>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id)
    )
}

pub(crate) fn render_date_picker(node: &Node) -> String {
    let tokens = node.parse_props();
    let selected = node.value.as_deref().and_then(Date::parse);
    let (year, month) = selected
        .map(|date| (date.year() as i32, date.month() as u32))
        .or_else(|| {
            tokens
                .prop("month")
                .and_then(|prop| parse_year_month(prop.value))
        })
        .unwrap_or((2026, 1));
    let (prev_year, prev_month) = shift_month(year, month, -1);
    let (next_year, next_month) = shift_month(year, month, 1);
    let prev_arg = format!("{prev_year:04}-{prev_month:02}-01");
    let next_arg = format!("{next_year:04}-{next_month:02}-01");
    let disabled = control_disabled(node);
    let action_attr = preferred_action_attr(node, &[Action::SetValue, Action::Click]);
    let title = format!("{} {}", MONTH_NAMES[(month - 1) as usize], year);
    let mut grid = String::new();
    for day_name in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"] {
        let _ = write!(grid, r#"<span class="trel-cal-week">{day_name}</span>"#);
    }
    let blanks = calendar_weekday_monday(year, month, 1);
    for _ in 0..blanks {
        grid.push_str(r#"<span class="trel-cal-blank" aria-hidden="true"></span>"#);
    }
    let total_days = calendar_days_in_month(year, month);
    for day in 1..=total_days {
        let date_text = format!("{year:04}-{month:02}-{day:02}");
        let is_selected = selected
            .map(|date| {
                date.year() as i32 == year
                    && date.month() as u32 == month
                    && date.day() as u32 == day
            })
            .unwrap_or(false);
        let classes = if is_selected {
            "trel-cal-day is-selected"
        } else {
            "trel-cal-day"
        };
        let current = if is_selected {
            r#" aria-current="date""#
        } else {
            ""
        };
        let _ = write!(
            grid,
            r#"<button class="{classes}" type="button" data-node="{node_id}"{action_attr} data-trel-arg="{date_text}" aria-label="{date_text}"{current}{disabled}>{day}</button>"#,
            node_id = escape_html(&node.id)
        );
    }
    let footer = selected
        .map(|date| {
            format!(
                r#"<div class="trel-cal-foot">Selected · {}</div>"#,
                escape_html(&date.to_string())
            )
        })
        .unwrap_or_default();
    let label = if node.label.trim().is_empty() {
        "Date picker".to_string()
    } else {
        escape_html(&node.label)
    };
    format!(
        r#"<div class="trel-datepicker" role="group" aria-label="{label}" data-node="{node_id}"><div class="trel-cal-head"><button class="trel-cal-nav" type="button" data-node="{node_id}"{action_attr} data-trel-arg="{prev_arg}" aria-label="Previous month"{disabled}>{prev_icon}</button><span class="trel-cal-title">{title}</span><button class="trel-cal-nav" type="button" data-node="{node_id}"{action_attr} data-trel-arg="{next_arg}" aria-label="Next month"{disabled}>{next_icon}</button></div><div class="trel-cal-grid">{grid}</div>{footer}</div>"#,
        node_id = escape_html(&node.id),
        prev_icon = icon_svg("chevron-left", 15),
        next_icon = icon_svg("chevron-right", 15),
    )
}

pub(crate) fn render_time_picker(node: &Node) -> String {
    let tokens = node.parse_props();
    let id = dom_id(node);
    let label = escape_html(&node.label);
    let value = escape_html(node.value.as_deref().unwrap_or(""));
    let invalid = node.state.invalid.is_some();
    let invalid_class = if invalid { " is-invalid" } else { "" };
    let aria_invalid = if invalid {
        r#" aria-invalid="true""#
    } else {
        ""
    };
    let required = if node.state.required { " required" } else { "" };
    let required_mark = if node.state.required {
        r#"<span class="req" aria-hidden="true">*</span>"#
    } else {
        ""
    };
    let step = tokens.u32("step").unwrap_or(60).clamp(1, 3600);
    let error = field_error_html(node);
    format!(
        r#"<div class="field"><div class="field-row"><label class="field-label" for="{id}">{label}{required_mark}</label></div><div class="trel-time-wrap"><span class="trel-icon" aria-hidden="true">{icon}</span><input class="input trel-time{invalid_class}" id="{id}" type="time" value="{value}" step="{step}"{required}{aria_invalid}{disabled} data-node="{node_id}"{action_attr}></div>{error}</div>"#,
        icon = icon_svg("clock", 16),
        node_id = escape_html(&node.id),
        disabled = control_disabled(node),
        action_attr = preferred_action_attr(node, &[Action::SetValue, Action::SetText])
    )
}

pub(crate) fn render_color_picker(node: &Node) -> String {
    let id = dom_id(node);
    let value = node
        .value
        .as_deref()
        .filter(|v| v.starts_with('#') && (v.len() == 4 || v.len() == 7))
        .unwrap_or("#171717");
    let error = field_error_html(node);
    format!(
        r#"<div class="field"><div class="field-row"><label class="field-label" for="{id}">{label}</label></div><div class="trel-color-wrap"><input class="trel-color" id="{id}" type="color" value="{value}" data-node="{node_id}"{action_attr}{disabled}><span class="trel-color-hex">{value}</span></div>{error}</div>"#,
        label = escape_html(&node.label),
        value = escape_html(value),
        node_id = escape_html(&node.id),
        action_attr = preferred_action_attr(node, &[Action::SetValue, Action::Click]),
        disabled = control_disabled(node)
    )
}

pub(crate) fn render_rating(node: &Node) -> String {
    let tokens = node.parse_props();
    let max = tokens.u32("max").unwrap_or(5).clamp(1, 10);
    let value = node
        .value
        .as_deref()
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|value| value.is_finite())
        .unwrap_or(0.0);
    // The roving tab stop follows the last fully active star (`index <= value`),
    // so fractional values such as 2.5 activate stars 1-2 and tab to star 2.
    let active = if value >= 1.0 {
        (value.floor() as u32).clamp(1, max)
    } else {
        1
    };
    let action_attr = preferred_action_attr(node, &[Action::SetValue, Action::Click]);
    let mut stars = String::new();
    for index in 1..=max {
        let active_star = (index as f64) <= value;
        let class = if active_star {
            "trel-star is-active"
        } else {
            "trel-star"
        };
        let _ = write!(
            stars,
            r#"<button class="{class}" type="button" data-node="{node_id}"{action_attr} data-trel-arg="{index}" aria-label="{index} of {max}" tabindex="{tabindex}"{disabled}>{icon}</button>"#,
            node_id = escape_html(&node.id),
            disabled = control_disabled(node),
            tabindex = if index == active { "0" } else { "-1" },
            icon = icon_svg("star", 18)
        );
    }
    format!(
        r#"<div class="trel-rating" role="group"{aria} data-node="{node_id}">{stars}</div>"#,
        aria = aria_label_attr(node),
        node_id = escape_html(&node.id)
    )
}

pub(crate) fn render_tag_input(node: &Node) -> String {
    let id = dom_id(node);
    let raw_value = node.value.as_deref().unwrap_or("");
    let tag_list: Vec<&str> = raw_value
        .split(',')
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
        .collect();
    let action_attr = declared_action_attr(node, Action::SetText);
    let has_set_text = node.actions.contains(&Action::SetText);
    let tags: String = tag_list
        .iter()
        .enumerate()
        .map(|(index, tag)| {
            let remaining: Vec<&str> = tag_list
                .iter()
                .enumerate()
                .filter(|(other, _)| *other != index)
                .map(|(_, value)| *value)
                .collect();
            let remove = if node.state.enabled && has_set_text {
                format!(
                    r#"<button class="trel-tag-remove" type="button" data-node="{}" data-trel-action="set-text" data-trel-arg="{}" aria-label="Remove {}">{}</button>"#,
                    escape_html(&node.id),
                    escape_html(&remaining.join(", ")),
                    escape_html(tag),
                    icon_svg("x", 11)
                )
            } else if has_set_text {
                format!(
                    r#"<button class="trel-tag-remove" type="button" disabled aria-label="Remove {}">{}</button>"#,
                    escape_html(tag),
                    icon_svg("x", 11)
                )
            } else {
                String::new()
            };
            format!(
                r#"<span class="trel-tag-item" data-tag="{}"><span class="trel-tag-label">{}</span>{remove}</span>"#,
                escape_html(tag),
                escape_html(tag)
            )
        })
        .collect();
    let placeholder = node
        .description
        .as_ref()
        .map(|d| format!(r#" placeholder="{}""#, escape_html(d)))
        .unwrap_or_default();
    let error = field_error_html(node);
    format!(
        r#"<div class="field"><div class="field-row"><label class="field-label" for="{id}">{label}</label></div><div class="trel-tag-input" data-trel-tag-input data-tags="{value}"{aria_disabled}>{tags}<input class="input trel-tag-field" id="{id}" type="text" value=""{placeholder} data-node="{node_id}"{action_attr}{disabled}></div>{error}</div>"#,
        label = escape_html(&node.label),
        value = escape_html(raw_value),
        node_id = escape_html(&node.id),
        disabled = control_disabled(node),
        aria_disabled = aria_disabled(node)
    )
}

pub(crate) fn render_masked_input(node: &Node) -> String {
    let id = dom_id(node);
    let mask = node
        .description
        .clone()
        .unwrap_or_else(|| "XXXX-XXXX".into());
    let max_len = mask.chars().count();
    let value = escape_html(node.value.as_deref().unwrap_or(""));
    let error = field_error_html(node);
    let action_attr = declared_action_attr(node, Action::SetText);
    format!(
        r#"<div class="field"><div class="field-row"><label class="field-label" for="{id}">{label}</label></div><input class="input trel-masked" id="{id}" type="text" value="{value}" placeholder="{mask}" maxlength="{max_len}" inputmode="numeric" data-mask="{mask}" data-trel-masked data-node="{node_id}"{action_attr}{disabled}>{error}</div>"#,
        label = escape_html(&node.label),
        mask = escape_html(&mask),
        node_id = escape_html(&node.id),
        disabled = control_disabled(node)
    )
}

pub(crate) fn render_otp_input(node: &Node) -> String {
    let id = dom_id(node);
    let tokens = node.parse_props();
    let length = tokens.u32("length").unwrap_or(6).clamp(4, 10);
    let value = escape_html(node.value.as_deref().unwrap_or(""));
    let error = field_error_html(node);
    let action_attr = declared_action_attr(node, Action::SetText);
    format!(
        r#"<div class="field"><div class="field-row"><label class="field-label" for="{id}">{label}</label></div><input class="input trel-otp" id="{id}" type="text" value="{value}" maxlength="{length}" inputmode="numeric" autocomplete="one-time-code" aria-label="{label}" data-otp data-otp-length="{length}" data-trel-otp data-node="{node_id}"{action_attr}{disabled}>{error}</div>"#,
        label = escape_html(&node.label),
        node_id = escape_html(&node.id),
        disabled = control_disabled(node)
    )
}

pub(crate) fn render_select_inline(node: &Node) -> String {
    let (prefix, rest) = match node.label.split_once(':') {
        Some((p, r)) => (p.trim().to_string(), r.trim().to_string()),
        None => (String::new(), node.label.clone()),
    };
    let display_label = if prefix.eq_ignore_ascii_case("filter") {
        rest.clone()
    } else if !prefix.is_empty() {
        format!("{prefix} · {rest}")
    } else {
        node.label.clone()
    };
    let value = node.value.clone().unwrap_or_default();
    let disabled = control_disabled(node);
    let action_attr = preferred_action_attr(node, &[Action::SetValue, Action::Click]);
    let title = node
        .description
        .clone()
        .map(|d| {
            format!(
                r#" title="{}" data-options="{}""#,
                escape_html(&d),
                escape_html(&d)
            )
        })
        .unwrap_or_default();
    format!(
        r#"<button class="select-inline" type="button" aria-label="{}"{action_attr} data-node="{}"{disabled}{title}><span class="select-inline__label">{}</span><span class="select-inline__value">{}</span>{CHEVRON_SVG}</button>"#,
        escape_html(&node.label),
        escape_html(&node.id),
        escape_html(&display_label),
        escape_html(&value)
    )
}
