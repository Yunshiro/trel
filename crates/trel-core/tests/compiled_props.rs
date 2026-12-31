use trel_core::{
    all_schemas, schema, Alignment, CompiledProps, DatePickerBuilder, DescriptionMode, GridBuilder,
    Node, PaddingBuilder, PinSide, PropDiagnosticKind, PropValue, Role, SliderBuilder,
    StackBuilder, TableBuilder, TextInputBuilder, TooltipPlacement, ValueConstraint, WrapAlignment,
    WrapBuilder, YearMonth,
};

fn valid_value_for(constraint: ValueConstraint) -> String {
    match constraint {
        ValueConstraint::Int { min, .. } => min.to_string(),
        ValueConstraint::Number { min, .. } => min.to_string(),
        ValueConstraint::Enum(values) => values
            .first()
            .copied()
            .expect("enum constraint has a value")
            .to_string(),
        ValueConstraint::Text => "value".to_string(),
        ValueConstraint::YearMonth => "2026-06".to_string(),
        ValueConstraint::Offset => "20px".to_string(),
    }
}

fn full_description(role: Role) -> String {
    let component = schema(role);
    let mut parts = Vec::new();
    for flag in component.description.flags {
        parts.push(flag.name.to_string());
    }
    for prop in component.description.props {
        parts.push(format!("{}={}", prop.key, valid_value_for(prop.constraint)));
    }
    parts.push("bogus=1".to_string());
    parts.push("unknown-token".to_string());
    parts.join(" ")
}

fn assert_compiled_matches_parsed(role: Role, description: &str) {
    let parsed = schema(role).description.parse(role, description);
    let compiled = role.compile_props(description);

    assert_eq!(compiled.role(), role);
    assert_eq!(compiled.description(), parsed.description);
    assert_eq!(
        compiled
            .flags()
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        parsed.flags
    );
    assert_eq!(compiled.free_text(), parsed.free_text);
    assert_eq!(compiled.diagnostics(), parsed.diagnostics());
    assert_eq!(compiled.is_valid(), parsed.is_valid());
    assert_eq!(
        compiled
            .raw_tokens()
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        parsed.raw_tokens()
    );

    for token in parsed.raw_tokens() {
        assert_eq!(
            compiled.has_flag(token),
            parsed.has_flag(token),
            "{role:?} has_flag({token:?})"
        );
        if let Some((key, _)) = token.split_once('=') {
            assert_eq!(compiled.get(key), parsed.get(key), "{role:?} get({key:?})");
            assert_eq!(compiled.u32(key), parsed.u32(key), "{role:?} u32({key:?})");
            assert_eq!(compiled.f64(key), parsed.f64(key), "{role:?} f64({key:?})");
        }
    }

    let parsed_props = parsed
        .props
        .iter()
        .map(|prop| (prop.key, prop.value))
        .collect::<Vec<_>>();
    let compiled_props = compiled
        .props()
        .iter()
        .map(|prop| (prop.key(), prop.raw()))
        .collect::<Vec<_>>();
    assert_eq!(compiled_props, parsed_props, "{role:?} props");

    let component = schema(role);
    for prop in compiled.props() {
        let spec = component.prop(prop.key()).expect("declared prop");
        assert_eq!(
            prop.is_valid(),
            spec.constraint.validate(prop.raw()).is_ok(),
            "{role:?} prop {} validity",
            prop.key()
        );
        match spec.constraint {
            ValueConstraint::Int { .. } => {
                assert_eq!(prop.as_int(), prop.raw().parse::<u32>().ok());
                assert_eq!(prop.value().is_some(), prop.raw().parse::<u32>().is_ok());
            }
            ValueConstraint::Number { .. } => {
                let expected = prop
                    .raw()
                    .parse::<f64>()
                    .ok()
                    .filter(|value| value.is_finite());
                assert_eq!(prop.as_number(), expected);
                assert_eq!(prop.value().is_some(), expected.is_some());
            }
            ValueConstraint::Enum(values) => {
                let expected = values.contains(&prop.raw()).then(|| prop.raw());
                assert_eq!(prop.as_enum(), expected);
            }
            ValueConstraint::Text => {
                assert_eq!(prop.as_str(), Some(prop.raw()));
                assert!(matches!(prop.value(), Some(PropValue::Text(text)) if text == prop.raw()));
            }
            ValueConstraint::YearMonth => {
                assert_eq!(prop.as_year_month(), YearMonth::parse(prop.raw()));
            }
            ValueConstraint::Offset => {
                assert_eq!(prop.as_int(), prop.raw().parse::<u32>().ok());
                assert!(prop.value().is_some());
            }
        }
    }
    for key in ["bogus", "missing", "cols", "gap", "pin", "month", "suffix"] {
        assert_eq!(
            compiled.prop(key).map(|prop| prop.raw()),
            parsed.prop(key).map(|prop| prop.value)
        );
        assert_eq!(compiled.get(key), parsed.get(key));
    }

    // CompiledProps is a clean owned snapshot that round-trips through serde.
    let json = serde_json::to_string(&compiled).expect("serialize compiled props");
    let restored: CompiledProps = serde_json::from_str(&json).expect("deserialize compiled props");
    assert_eq!(restored, compiled);
}

#[test]
fn layout_typed_accessors_apply_defaults_and_clamping() {
    let grid = Role::Grid.compile_props("cols=3 gap=8");
    assert!(grid.is_valid());
    assert_eq!(grid.int("cols"), Some(3));
    assert_eq!(grid.int_or("gap", 0), 8);
    assert_eq!(
        grid.grid_props(None),
        trel_core::GridProps { columns: 3, gap: 8 }
    );
    assert_eq!(
        grid.grid_props(Some(5)),
        trel_core::GridProps { columns: 3, gap: 8 }
    );

    let defaults = Role::Grid.compile_props("");
    assert!(defaults.is_valid());
    assert_eq!(
        defaults.grid_props(None),
        trel_core::GridProps {
            columns: 2,
            gap: 12
        }
    );
    assert_eq!(
        defaults.grid_props(Some(5)),
        trel_core::GridProps {
            columns: 5,
            gap: 12
        }
    );

    let invalid_grid = Role::Grid.compile_props("cols=99 gap=abc");
    assert!(!invalid_grid.is_valid());
    let codes: Vec<&str> = invalid_grid
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.code())
        .collect();
    assert_eq!(codes, vec!["props/out-of-range", "props/invalid-value"]);
    // Tolerant typed parsing keeps the parsed integer for renderer-compatible clamping.
    assert_eq!(invalid_grid.int("cols"), Some(99));
    assert_eq!(invalid_grid.grid_props(None).columns, 12);
    assert_eq!(invalid_grid.grid_props(None).gap, 12);
    assert!(matches!(
        invalid_grid.validate().unwrap_err()[0].kind,
        PropDiagnosticKind::OutOfRange { ref key, .. } if key == "cols"
    ));

    let empty_padding = Role::Padding.compile_props("");
    assert_eq!(
        empty_padding.padding(None),
        trel_core::PaddingEdges {
            top: 12,
            right: 12,
            bottom: 12,
            left: 12
        }
    );
    assert_eq!(
        empty_padding.padding(Some(20)),
        trel_core::PaddingEdges {
            top: 20,
            right: 20,
            bottom: 20,
            left: 20
        }
    );
    let padding = Role::Padding.compile_props("p=8 px=16 py=4 pt=2");
    assert!(padding.is_valid());
    assert_eq!(
        padding.padding(None),
        trel_core::PaddingEdges {
            top: 2,
            right: 16,
            bottom: 4,
            left: 16
        }
    );
    // Legacy preview precedence: the node-level fallback base wins over `p`.
    assert_eq!(
        padding.padding(Some(20)),
        trel_core::PaddingEdges {
            top: 2,
            right: 16,
            bottom: 4,
            left: 16
        }
    );
    assert_eq!(
        Role::Padding.compile_props("p=8").padding(Some(20)),
        trel_core::PaddingEdges {
            top: 20,
            right: 20,
            bottom: 20,
            left: 20
        }
    );
    let clamped_padding = Role::Padding.compile_props("p=999 px=abc pt=300");
    assert_eq!(
        clamped_padding.padding(None),
        trel_core::PaddingEdges {
            top: 256,
            right: 256,
            bottom: 256,
            left: 256
        }
    );
    assert_eq!(
        clamped_padding
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code())
            .collect::<Vec<_>>(),
        vec![
            "props/out-of-range",
            "props/invalid-value",
            "props/out-of-range"
        ]
    );

    let wrap_default = Role::Wrap.compile_props("");
    assert_eq!(
        wrap_default.wrap_props(),
        trel_core::WrapProps {
            gap: 12,
            alignment: WrapAlignment::Center
        }
    );
    let wrap_start = Role::Wrap.compile_props("start gap=999");
    assert_eq!(wrap_start.wrap_alignment(), WrapAlignment::Start);
    assert_eq!(wrap_start.wrap_props().gap, 96);
    assert!(!wrap_start.is_valid());
    assert_eq!(
        Role::Wrap.compile_props("center end").wrap_alignment(),
        WrapAlignment::End
    );
    assert_eq!(WrapAlignment::parse("start"), Some(WrapAlignment::Start));
    assert_eq!(WrapAlignment::parse("nope"), None);

    let stack_default = Role::Stack.compile_props("");
    assert_eq!(stack_default.alignment(), Alignment::TopLeft);
    assert_eq!(Alignment::TopLeft.as_token(), "top-left");
    assert_eq!(
        Role::Stack.compile_props("center").alignment(),
        Alignment::Center
    );
    // First recognized alignment token wins when several are present.
    assert_eq!(
        Role::Stack.compile_props("top-right stretch").alignment(),
        Alignment::TopRight
    );
    assert_eq!(
        Role::Positioned.compile_props("bottom-right").alignment(),
        Alignment::BottomRight
    );

    let tooltip = Role::Tooltip.compile_props("");
    assert_eq!(tooltip.tooltip_placement(), TooltipPlacement::Top);
    assert_eq!(
        Role::Tooltip
            .compile_props("bottom left")
            .tooltip_placement(),
        TooltipPlacement::Bottom
    );
    assert_eq!(
        Role::Tooltip
            .compile_props("left right")
            .tooltip_placement(),
        TooltipPlacement::Left
    );
    assert_eq!(
        Role::Tooltip.compile_props("right").tooltip_placement(),
        TooltipPlacement::Right
    );
    assert_eq!(
        Role::Tooltip
            .compile_props("bottom")
            .tooltip_placement()
            .as_str(),
        "bottom"
    );

    let scroll_vertical = Role::Scroll.compile_props("");
    assert_eq!(
        scroll_vertical.scroll_props(None),
        trel_core::ScrollProps {
            horizontal: false,
            max_width: None,
            max_height: Some(240)
        }
    );
    assert_eq!(
        Role::Scroll.compile_props("max-h=10").scroll_props(None),
        trel_core::ScrollProps {
            horizontal: false,
            max_width: None,
            max_height: Some(32)
        }
    );
    assert_eq!(
        Role::Scroll
            .compile_props("horizontal max-w=9999")
            .scroll_props(None),
        trel_core::ScrollProps {
            horizontal: true,
            max_width: Some(4096),
            max_height: None
        }
    );
    assert_eq!(
        Role::Scroll
            .compile_props("horizontal")
            .scroll_props(Some(300)),
        trel_core::ScrollProps {
            horizontal: true,
            max_width: Some(300),
            max_height: None
        }
    );
    assert_eq!(
        Role::Scroll.compile_props("horizontal").scroll_props(None),
        trel_core::ScrollProps {
            horizontal: true,
            max_width: None,
            max_height: None
        }
    );
}

#[test]
fn table_input_and_value_typed_options_match_renderer_defaults() {
    let table = Role::Table.compile_props("sticky virtual dense striped page=3 page-size=999");
    assert!(!table.is_valid());
    assert_eq!(
        table
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code())
            .collect::<Vec<_>>(),
        vec!["props/out-of-range"]
    );
    let table_props = table.table_props();
    assert!(table_props.sticky);
    assert!(table_props.virtualized);
    assert!(table_props.dense);
    assert!(table_props.striped);
    assert_eq!(table_props.page, 3);
    assert_eq!(table_props.page_size, Some(500));
    let table_defaults = Role::Table.compile_props("").table_props();
    assert!(!table_defaults.sticky);
    assert_eq!(table_defaults.page, 1);
    assert_eq!(table_defaults.page_size, None);

    let header = Role::ColumnHeader.compile_props("hidden w=9999 pin=right");
    assert!(!header.is_valid());
    assert_eq!(header.diagnostics()[0].code(), "props/out-of-range");
    let header_props = header.column_header_props();
    assert!(header_props.hidden);
    assert_eq!(header_props.width, Some(960));
    assert_eq!(header_props.pin, Some(PinSide::Right));
    assert_eq!(header.enum_value("pin"), Some("right"));

    let bad_header = Role::ColumnHeader.compile_props("w=10 pin=center");
    assert!(!bad_header.is_valid());
    assert_eq!(
        bad_header
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code())
            .collect::<Vec<_>>(),
        vec!["props/out-of-range", "props/invalid-value"]
    );
    let bad_header_props = bad_header.column_header_props();
    assert_eq!(bad_header_props.width, Some(32));
    assert_eq!(bad_header_props.pin, None);
    assert_eq!(bad_header.get("pin"), Some("center"));

    assert_eq!(
        Role::Row.compile_props("depth=4").row_props(),
        trel_core::RowProps { depth: 4 }
    );
    assert_eq!(Role::Row.compile_props("").row_props().depth, 0);

    let input = Role::TextInput
        .compile_props("password clear mono counter maxlength=20 prefix=# suffix=rows Email");
    assert!(input.is_valid());
    let input_props = input.text_input_props();
    assert_eq!(input_props.hint, "Email");
    assert!(input_props.password);
    assert!(input_props.clear);
    assert!(input_props.mono);
    assert!(input_props.counter);
    assert_eq!(input_props.max_length, Some(20));
    assert_eq!(input_props.prefix.as_deref(), Some("#"));
    assert_eq!(input_props.suffix.as_deref(), Some("rows"));
    assert_eq!(input.text("prefix"), Some("#"));

    let empty_affix = Role::TextInput.compile_props("prefix= suffix= tail");
    assert!(!empty_affix.is_valid());
    assert_eq!(empty_affix.text("prefix"), Some(""));
    assert_eq!(empty_affix.text_input_props().prefix, None);
    assert_eq!(empty_affix.free_text(), "tail");
    assert_eq!(
        empty_affix
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code())
            .collect::<Vec<_>>(),
        vec!["props/invalid-value", "props/invalid-value"]
    );

    let slider_default = Role::Slider.compile_props("").slider_props();
    assert_eq!(slider_default.min, 0.0);
    assert_eq!(slider_default.max, 100.0);
    assert_eq!(slider_default.step, 1.0);
    assert_eq!(slider_default.suffix, "");
    let slider = Role::Slider
        .compile_props("min=10 max=5 step=-1 suffix=%")
        .slider_props();
    assert_eq!(slider.min, 10.0);
    assert_eq!(slider.max, 11.0);
    assert_eq!(slider.step, 1.0);
    assert_eq!(slider.suffix, "%");
    assert!(
        (Role::Slider
            .compile_props("min=2.5 max=7.5 step=0.5 suffix=x")
            .slider_props()
            .step
            - 0.5)
            .abs()
            < f64::EPSILON
    );

    let number_default = Role::NumberInput.compile_props("").number_input_props();
    assert_eq!(number_default.min, None);
    assert_eq!(number_default.max, None);
    assert_eq!(number_default.step, None);
    assert_eq!(number_default.prefix, None);
    assert_eq!(number_default.suffix, None);
    let number = Role::NumberInput
        .compile_props("min=-2.5 max=10 step=0.25 prefix=$ suffix=usd")
        .number_input_props();
    assert_eq!(number.min, Some(-2.5));
    assert_eq!(number.max, Some(10.0));
    assert_eq!(number.step, Some(0.25));
    assert_eq!(number.prefix.as_deref(), Some("$"));
    assert_eq!(number.suffix.as_deref(), Some("usd"));
    assert_eq!(
        Role::NumberInput
            .compile_props("step=-5")
            .number_input_props()
            .step,
        None
    );

    let date = Role::DatePicker.compile_props("month=2026-06");
    assert!(date.is_valid());
    assert_eq!(
        date.year_month("month"),
        Some(YearMonth {
            year: 2026,
            month: 6
        })
    );
    assert_eq!(date.year_month("month").unwrap().to_string(), "2026-06");
    assert_eq!(
        YearMonth::new(2026, 6),
        Some(YearMonth {
            year: 2026,
            month: 6
        })
    );
    assert_eq!(YearMonth::new(0, 1), None);
    assert_eq!(YearMonth::new(2026, 13), None);
    assert_eq!(YearMonth::parse("2026-00"), None);
    assert_eq!(YearMonth::parse("0000-01"), None);
    assert_eq!(YearMonth::parse("2026-06-01"), None);
    let bad_date = Role::DatePicker.compile_props("month=2026-13");
    assert!(!bad_date.is_valid());
    assert_eq!(bad_date.year_month("month"), None);
    assert_eq!(bad_date.diagnostics()[0].code(), "props/invalid-value");

    let textarea = Role::Textarea.compile_props("Note=anything; a=b c");
    assert!(textarea.is_valid());
    assert_eq!(textarea.free_text(), "Note=anything; a=b c");
    assert_eq!(textarea.get("a"), Some("b"));
}

#[test]
fn checked_compilation_reports_invalid_tokens_and_errors() {
    let bad = Node::new("grid", Role::Grid, "Grid").description("cols=0 gap=x extra=1 unknown");
    let compiled = bad.compile_props();
    assert!(!compiled.is_valid());
    assert_eq!(
        compiled
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code())
            .collect::<Vec<_>>(),
        vec![
            "props/out-of-range",
            "props/invalid-value",
            "props/unknown-prop",
            "props/unknown-token"
        ]
    );
    assert!(compiled.validate().is_err());
    let errors = bad.compile_props_checked().unwrap_err();
    assert_eq!(errors, compiled.diagnostics());
    assert_eq!(
        Role::Grid
            .compile_props_checked("cols=3")
            .unwrap()
            .int("cols"),
        Some(3)
    );
    assert_eq!(
        Role::Grid
            .compile_props_checked("cols=3 bogus=1")
            .unwrap_err()
            .len(),
        1
    );
    assert_eq!(
        schema(Role::Grid).compile_props(Some("cols=3")).int("cols"),
        Some(3)
    );
    assert_eq!(Role::Grid.parse_props("cols=3").u32("cols"), Some(3));
    assert_eq!(
        Role::Grid.parse_props("cols=3").diagnostics(),
        schema(Role::Grid)
            .description
            .parse(Role::Grid, "cols=3")
            .diagnostics()
    );
    assert_eq!(
        Node::new("ok", Role::Grid, "Grid")
            .description("cols=3")
            .compile_props_checked()
            .unwrap()
            .grid_props(None)
            .columns,
        3
    );
}

#[test]
fn compiled_props_preserve_node_serde_builders_and_legacy_description() {
    let table = TableBuilder::new("tasks", "Tasks")
        .sticky()
        .virtualized()
        .dense()
        .striped()
        .page_slice(2, 10)
        .column(
            trel_core::ColumnHeaderBuilder::new("tasks/header/title", "Title")
                .width(160)
                .pin_left(),
        )
        .row(trel_core::RowBuilder::new("tasks/row/1", "Row").depth(2))
        .try_build()
        .unwrap();
    assert_eq!(
        table.description.as_deref(),
        Some("sticky virtual dense striped page=2 page-size=10")
    );
    let table_props = table.compile_props().table_props();
    assert_eq!(table_props.page, 2);
    assert_eq!(table_props.page_size, Some(10));
    let column_props = table.children[0].compile_props().column_header_props();
    assert_eq!(column_props.width, Some(160));
    assert_eq!(column_props.pin, Some(PinSide::Left));
    assert_eq!(table.children[1].compile_props().row_props().depth, 2);

    let grid = GridBuilder::new("grid", "Grid")
        .cols(4)
        .gap(16)
        .fallback_cols(3)
        .try_build()
        .unwrap();
    let grid_props = grid.compile_props().grid_props(Some(3));
    assert_eq!(grid_props.columns, 4);
    assert_eq!(grid_props.gap, 16);

    let padding = PaddingBuilder::new("pad", "Pad")
        .all(8)
        .x(16)
        .y(12)
        .top(4)
        .try_build()
        .unwrap();
    assert_eq!(
        padding.compile_props().padding(None),
        trel_core::PaddingEdges {
            top: 4,
            right: 16,
            bottom: 12,
            left: 16
        }
    );

    let wrap = WrapBuilder::new("wrap", "Wrap")
        .gap(8)
        .start()
        .try_build()
        .unwrap();
    assert_eq!(
        wrap.compile_props().wrap_props().alignment,
        WrapAlignment::Start
    );

    let stack = StackBuilder::new("stack", "Stack")
        .center()
        .try_build()
        .unwrap();
    assert_eq!(stack.compile_props().alignment(), Alignment::Center);

    let input = TextInputBuilder::new("input", "Title")
        .password()
        .max_length(40)
        .prefix("#")
        .hint("Enter a title")
        .try_build()
        .unwrap();
    let input_props = input.compile_props().text_input_props();
    assert!(input_props.password);
    assert_eq!(input_props.max_length, Some(40));
    assert_eq!(input_props.hint, "Enter a title");

    let slider = SliderBuilder::new("slider", "Budget")
        .min(0.0)
        .max(100.0)
        .step(5.0)
        .suffix("%")
        .try_build()
        .unwrap();
    let slider_props = slider.compile_props().slider_props();
    assert_eq!(slider_props.step, 5.0);
    assert_eq!(slider_props.suffix, "%");

    let date = DatePickerBuilder::new("date", "Date")
        .month("2026-06")
        .try_build()
        .unwrap();
    assert_eq!(
        date.compile_props().year_month("month"),
        Some(YearMonth {
            year: 2026,
            month: 6
        })
    );

    // Node serde shape is unchanged: no compiled cache leaks into JSON.
    let node = Node::new("button", Role::Button, "Save")
        .description("small")
        .action(trel_core::Action::Click);
    let value = serde_json::to_value(&node).unwrap();
    let object = value.as_object().unwrap();
    assert_eq!(object.get("description"), Some(&serde_json::json!("small")));
    assert!(!object.contains_key("compiled_props"));
    let restored: Node = serde_json::from_value(value).unwrap();
    assert_eq!(restored, node);
    assert_eq!(restored.compile_props(), node.compile_props());

    let old_json = serde_json::json!({
        "id": "grid",
        "role": "grid",
        "label": "Grid",
        "description": "cols=3 gap=8",
        "state": { "enabled": true, "focused": false },
        "origin": { "trust": "chrome", "source": "framework", "author": "system" }
    });
    let old_node: Node = serde_json::from_value(old_json).unwrap();
    assert_eq!(old_node.compile_props().int("cols"), Some(3));
    assert!(old_node.compile_props().is_valid());

    // Legacy borrowed parse remains available and matches compiled output.
    let parsed = node.parse_props();
    assert!(parsed.has_flag("small"));
    assert_eq!(parsed.role, Role::Button);
    assert_eq!(
        node.compile_props().has_flag("small"),
        parsed.has_flag("small")
    );
}

#[test]
fn compiled_props_parity_across_all_94_roles() {
    assert_eq!(all_schemas().len(), 94);
    assert_eq!(Role::ALL.len(), 94);

    for role in Role::ALL {
        let component = schema(role);
        let description = full_description(role);
        assert_compiled_matches_parsed(role, &description);

        match component.description.mode {
            DescriptionMode::FreeText => {
                let compiled = role.compile_props(&description);
                assert!(compiled.is_valid());
                assert_eq!(compiled.free_text(), description);
                assert_eq!(compiled.props().len(), 0);
                assert_eq!(compiled.flags().len(), 0);
            }
            DescriptionMode::Tokens => {
                let compiled = role.compile_props(&description);
                assert!(!compiled.is_valid());
                assert!(compiled.free_text().is_empty());
            }
            DescriptionMode::Mixed => {
                let compiled = role.compile_props(&description);
                assert_eq!(
                    compiled
                        .diagnostics()
                        .iter()
                        .map(|diagnostic| diagnostic.code())
                        .collect::<Vec<_>>(),
                    vec!["props/unknown-prop"]
                );
                assert!(compiled.free_text().contains("bogus=1"));
                assert!(compiled.free_text().contains("unknown-token"));
            }
        }
        assert_compiled_matches_parsed(role, "");
        assert_compiled_matches_parsed(role, "unknown=1 also <script> done");
    }
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn below(&mut self, upper: usize) -> usize {
        (self.next() % upper as u64) as usize
    }
}

#[test]
fn compiled_props_random_description_parity_for_every_role() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let junk = [
        "bogus=1",
        "unknown",
        "extra",
        "=empty",
        "key=",
        "<script>",
        "small",
        "center",
        "horizontal",
        "prefix=",
        "cols=0",
        "cols=999",
        "gap=abc",
        "min=NaN",
        "max=-1",
        "step=0",
        "pin=center",
        "month=2026-13",
        "page-size=9999",
    ];
    for component in all_schemas() {
        let role = component.role;
        let mut pool: Vec<String> = Vec::new();
        for flag in component.description.flags {
            pool.push(flag.name.to_string());
            pool.push(format!("{} extra", flag.name));
        }
        for prop in component.description.props {
            pool.push(format!("{}={}", prop.key, valid_value_for(prop.constraint)));
            pool.push(format!("{}=0", prop.key));
            pool.push(format!("{}=999999999999", prop.key));
            pool.push(format!("{}=abc", prop.key));
            pool.push(format!("{}=", prop.key));
        }
        pool.extend(junk.iter().map(|token| (*token).to_string()));
        if pool.is_empty() {
            pool.extend(junk.iter().map(|token| (*token).to_string()));
        }
        for _ in 0..12 {
            let count = rng.below(8);
            let mut parts = Vec::new();
            for _ in 0..count {
                let index = rng.below(pool.len());
                parts.push(pool[index].clone());
            }
            let description = parts.join(" ");
            assert_compiled_matches_parsed(role, &description);
        }
    }
}
