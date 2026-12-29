use trel_spec::{explain, parse_str, validate_theme_path, FieldType};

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

    fn index(&mut self, len: usize) -> usize {
        (self.next() as usize) % len
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.index(items.len())]
    }
}

fn base_spec() -> String {
    include_str!("../../../examples/tasks/app.toml").replace("\r\n", "\n")
}

fn assert_diagnostics_well_formed(source_len: usize, diagnostics: &[trel_spec::Diagnostic]) {
    assert!(!diagnostics.is_empty(), "len {source_len}");
    for diag in diagnostics {
        assert!(diag.code.starts_with("TREL-SPEC-"), "code `{}`", diag.code);
        assert!(!diag.code.trim().is_empty());
        assert!(!diag.message.trim().is_empty());
        assert_eq!(diag.location.file, "fuzz.toml");
        assert!(diag.location.pointer.is_empty() || diag.location.pointer.starts_with('/'));
        if let Some(expected) = &diag.expected {
            assert!(!expected.trim().is_empty());
        }
    }
}

#[test]
fn deterministic_fuzz_of_spec_parser_never_panics() {
    let alphabet = [
        "schema",
        "app",
        "name",
        "store",
        "store_path",
        "sqlite",
        "memory",
        ".sqlite3",
        "types",
        "enums",
        "screens",
        "dialogs",
        "patterns",
        "color",
        "Task",
        "Tasks",
        "Priority",
        "Uuid",
        "Text",
        "Bool",
        "Date",
        "?",
        "1",
        "0",
        "-",
        ".",
        ",",
        "=",
        "\"",
        "'",
        "\n",
        "\r\n",
        " ",
        "\t",
        "[",
        "]",
        "{",
        "}",
        "#",
        "<",
        ">",
        ";",
        "\\",
        "\0",
        "\u{00e9}",
        "\u{1f642}",
    ];
    let mut rng = Rng(0x5eed_0f5e_cfa7_ec70);
    for _ in 0..500 {
        let len = rng.index(120);
        let mut source = String::new();
        for _ in 0..len {
            source.push_str(rng.pick(&alphabet));
        }
        match parse_str(&source, "fuzz.toml") {
            Ok(spec) => {
                let again = parse_str(&source, "fuzz.toml").expect("valid source must parse twice");
                assert_eq!(
                    trel_spec::spec_fingerprint(&spec),
                    trel_spec::spec_fingerprint(&again)
                );
                assert!(serde_json::to_value(&spec).is_ok());
            }
            Err(diagnostics) => assert_diagnostics_well_formed(source.len(), &diagnostics),
        }
    }
}

#[test]
fn deterministic_mutations_of_example_spec_never_panic() {
    let base = base_spec();
    let mut rng = Rng(0xbad5_eed5_dead_beef);
    let insertions = [
        "\"",
        "'",
        "[",
        "]",
        "=",
        "\n",
        "\r\n",
        "#",
        "\\",
        "\0",
        " schema = 2",
        "?",
        ":",
        ".",
        "..",
        "<script>",
        "\u{00e9}",
        "\u{1f642}",
    ];
    for _ in 0..250 {
        let mut chars: Vec<char> = base.chars().collect();
        let edits = 1 + rng.index(6);
        for _ in 0..edits {
            if chars.is_empty() {
                break;
            }
            match rng.index(4) {
                0 => {
                    let pos = rng.index(chars.len());
                    chars.remove(pos);
                }
                1 => {
                    let pos = rng.index(chars.len());
                    let insertion = rng.pick(&insertions);
                    for (offset, ch) in insertion.chars().enumerate() {
                        chars.insert(pos + offset, ch);
                    }
                }
                2 => {
                    let pos = rng.index(chars.len());
                    *chars.get_mut(pos).unwrap() = rng.pick(&insertions).chars().next().unwrap();
                }
                _ => {
                    let pos = rng.index(chars.len());
                    let end = (pos + 1 + rng.index(12)).min(chars.len());
                    chars.drain(pos..end);
                }
            }
        }
        let source: String = chars.into_iter().collect();
        match parse_str(&source, "fuzz.toml") {
            Ok(spec) => {
                assert!(!spec.app.name.is_empty());
                let again = parse_str(&source, "fuzz.toml").expect("valid source must parse twice");
                assert_eq!(
                    trel_spec::spec_fingerprint(&spec),
                    trel_spec::spec_fingerprint(&again)
                );
            }
            Err(diagnostics) => assert_diagnostics_well_formed(source.len(), &diagnostics),
        }
    }
}

#[test]
fn deterministic_fuzz_of_field_type_parser_never_panics() {
    let alphabet = [
        "Uuid", "Bool", "Date", "Text", "Enum", "Int", "?", "(", ")", "[", "]", ",", ".", ".", "=",
        "-", "0", "1", "9", "25", "80", "_", " ", "\t", "\n", "\0", "\u{00e9}", "<", ">", "\"",
    ];
    let mut rng = Rng(0x1234_abcd_5678_ef01);
    for _ in 0..1000 {
        let len = rng.index(24);
        let mut raw = String::new();
        for _ in 0..len {
            raw.push_str(rng.pick(&alphabet));
        }
        match FieldType::parse(&raw) {
            Ok(ty) => {
                assert!(!ty.notation().is_empty());
                assert!(
                    FieldType::parse(&ty.notation()).is_ok(),
                    "notation round trip `{raw}`"
                );
            }
            Err(reason) => assert!(!reason.trim().is_empty(), "empty error for `{raw}`"),
        }
    }
    assert!(FieldType::parse("Uuid").is_ok());
    assert!(FieldType::parse("Date?").is_ok());
    assert!(FieldType::parse("Text(1..=80)").is_ok());
    assert!(FieldType::parse("Text(abc)").is_err());
    assert!(FieldType::parse("").is_err());
}

#[test]
fn deterministic_fuzz_of_theme_path_validation_never_panics() {
    let alphabet = [
        "design",
        "tokens",
        ".toml",
        ".json",
        "/",
        "\\",
        ".",
        "..",
        ":",
        "C:",
        "\0",
        "\n",
        " ",
        "a",
        "b",
        "-",
        "_",
        "\u{00e9}",
        "\u{1f642}",
    ];
    let mut rng = Rng(0xfeed_1234_5678_9abc);
    for _ in 0..1000 {
        let len = rng.index(10);
        let mut path = String::new();
        for _ in 0..len {
            path.push_str(rng.pick(&alphabet));
        }
        if let Err(reason) = validate_theme_path(&path) {
            assert!(!reason.trim().is_empty(), "empty reason for `{path:?}`");
        } else {
            assert!(!path.is_empty());
            assert!(path.to_ascii_lowercase().ends_with(".toml"));
            assert!(!path.contains('\\'));
            assert!(!path.contains(':'));
            assert!(!path.starts_with('/'));
        }
    }
    // `explain` is a pure lookup over arbitrary codes.
    for code in ["", "TREL-SPEC-0001", "TREL-GEN-0001", "nope", "\0"] {
        let _ = explain(code);
    }
}
