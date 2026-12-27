use serde_json::{json, Map, Value};
use trel_runtime::query::evaluate;
use trel_runtime::schema::validate_with_defaults;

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

fn sample_state() -> Value {
    json!({
        "tasks": {
            "total": 3,
            "ratio": 0.75,
            "done": false,
            "title": "Buy milk",
            "items": [
                { "title": "Buy milk", "done": false, "priority": "High", "count": 2 },
                { "title": "Write docs", "done": true, "priority": "Low", "count": 5 }
            ],
            "tags": ["a", "b"],
            "nothing": null
        },
        "dialog": null,
        "unicode": "漢字🙂",
        "empty": []
    })
}

#[test]
fn deterministic_fuzz_of_query_parser_never_panics() {
    let alphabet = [
        "tasks",
        "total",
        "title",
        "done",
        "items",
        "tags",
        ".",
        "|",
        "(",
        ")",
        "any",
        "all",
        "contains",
        "==",
        "!=",
        "<",
        "<=",
        ">",
        ">=",
        "=",
        "!",
        "\"",
        "'",
        "\\",
        "\\\"",
        "\\n",
        "\\t",
        "\\x",
        "0",
        "1",
        "-",
        ".5",
        "1.2.3",
        " ",
        "\t",
        "\n",
        "\r\n",
        "\0",
        "\u{00e9}",
        "\u{1f642}",
        "<>",
        "[]",
        "{}",
        "true",
        "false",
        "null",
        "$",
        "%",
        "&",
        ";",
        ",",
    ];
    let mut rng = Rng(0x5eed_1234_abcd_9876);
    let state = sample_state();
    for _ in 0..1200 {
        let len = rng.index(50);
        let mut query = String::new();
        for _ in 0..len {
            query.push_str(rng.pick(&alphabet));
        }
        match evaluate(&state, &query) {
            Ok(_) => {}
            Err(error) => {
                assert_eq!(error.code, "expect/query");
                assert!(!error.message.trim().is_empty());
            }
        }
    }
    // Very long and deeply punctuated inputs must not overflow or panic.
    let long = "tasks.".repeat(2000) + "total == 3";
    assert!(evaluate(&state, &long).is_err());
    let long_string = format!("tasks.title == \"{}\"", "x".repeat(10_000));
    assert!(!evaluate(&state, &long_string).unwrap());
    let long_string_closed = format!("tasks.title == \"{}\"", "x");
    assert!(!evaluate(&state, &long_string_closed).unwrap());
}

#[test]
fn query_lexer_and_parser_boundary_cases() {
    let state = sample_state();
    for (query, expected_ok, expected_value) in [
        ("tasks.total == 3", true, Some(true)),
        ("tasks.total==3", true, Some(true)),
        ("  tasks.total\t==\n3  ", true, Some(true)),
        ("tasks.total == -0", true, Some(false)),
        ("tasks.ratio >= 0.75", true, Some(true)),
        ("tasks.title == \"\\\"quoted\\\"\"", true, Some(false)),
        ("tasks.title == \"unterminated", false, None),
        (r#"tasks.title == "trailing\\""#, true, Some(false)),
        ("tasks.title == \"\\", false, None),
        ("tasks.missing == 1", false, None),
        ("tasks.items | any(.count >= 5)", true, Some(true)),
        ("tasks.items | all(.count >= 2)", true, Some(true)),
        ("tasks.items | any(.missing == 1)", false, None),
        ("tasks.empty | any(. == 1)", false, None),
        ("tasks | any(.title == \"x\")", false, None),
        ("tasks.total = 3", false, None),
        ("tasks.total === 3", false, None),
        ("tasks.total !== 3", false, None),
        ("tasks.total < > 3", false, None),
        ("tasks.total == true", true, Some(false)),
        ("tasks.done == false", true, Some(true)),
        ("tasks.nothing == null", true, Some(true)),
        ("dialog == null", true, Some(true)),
        ("unicode == \"漢字🙂\"", true, Some(true)),
        ("", false, None),
        (" ", false, None),
        ("tasks.total | any(. == 3)", false, None),
        ("tasks.total contains \"3\"", false, None),
        ("tasks.tags contains \"a\"", true, Some(true)),
        ("tasks.title contains \"milk\"", true, Some(true)),
        ("tasks.total <= 3", true, Some(true)),
        ("tasks.total >= 4", true, Some(false)),
    ] {
        let result = evaluate(&state, query);
        match (result, expected_ok) {
            (Ok(value), true) => assert_eq!(Some(value), expected_value, "query `{query}`"),
            (Err(error), false) => assert_eq!(error.code, "expect/query", "query `{query}`"),
            (Ok(value), false) => panic!("query `{query}` unexpectedly evaluated to {value}"),
            (Err(error), true) => panic!("query `{query}` failed: {error:?}"),
        }
    }
}

fn random_json(rng: &mut Rng, depth: usize) -> Value {
    let choice = rng.index(if depth == 0 { 5 } else { 8 });
    match choice {
        0 => Value::Null,
        1 => Value::Bool(rng.index(2) == 0),
        2 => json!(rng.index(200) as i64 - 100),
        3 => json!(rng.index(1000) as f64 / 8.0),
        4 => {
            let strings = [
                "",
                "x",
                "hello",
                "2026-12-25",
                "00000000-0000-0000-0000-000000000001",
                "漢字🙂",
                "<script>",
                "\0",
            ];
            Value::String(rng.pick(&strings).to_string())
        }
        5 | 6 => {
            let len = rng.index(4);
            Value::Array((0..len).map(|_| random_json(rng, depth - 1)).collect())
        }
        _ => {
            let len = rng.index(4);
            let mut map = Map::new();
            let keys = ["a", "b", "title", "id", "date", "items", "extra"];
            for _ in 0..len {
                map.insert(rng.pick(&keys).to_string(), random_json(rng, depth - 1));
            }
            Value::Object(map)
        }
    }
}

fn random_schema(rng: &mut Rng, depth: usize) -> Value {
    let choices = [
        json!({ "type": "object" }),
        json!({ "type": "array" }),
        json!({ "type": "string" }),
        json!({ "type": "integer", "minimum": 0, "maximum": 10 }),
        json!({ "type": "number", "minimum": -1.5, "maximum": 1.5 }),
        json!({ "type": "boolean" }),
        json!({ "type": "null" }),
        json!({ "type": ["string", "null"] }),
        json!({ "enum": ["a", "b", 1, true, null] }),
        json!({ "type": "string", "format": "date" }),
        json!({ "type": "string", "format": "uuid" }),
        json!({ "type": "string", "minLength": 2, "maxLength": 4 }),
        json!({ "type": "string", "default": "x" }),
        json!({ "type": "object", "required": ["title"], "additionalProperties": false }),
        json!({
            "type": "object",
            "properties": {
                "title": { "type": "string", "minLength": 1, "maxLength": 80 },
                "count": { "type": "integer", "minimum": 1, "default": 1 },
                "due": { "type": ["string", "null"], "format": "date" },
                "items": { "type": "array", "items": { "type": "string" } }
            },
            "required": ["title"],
            "additionalProperties": false
        }),
        json!({ "not": "a schema object" }),
    ];
    let mut schema = choices[rng.index(choices.len())].clone();
    if depth > 0 && rng.index(3) == 0 {
        if let Some(map) = schema.as_object_mut() {
            map.insert(
                "properties".into(),
                json!({ "nested": random_schema(rng, depth - 1) }),
            );
            map.insert("type".into(), json!("object"));
        }
    }
    schema
}

#[test]
fn deterministic_fuzz_of_schema_validator_never_panics() {
    let mut rng = Rng(0x1234_5678_9abc_def0);
    for _ in 0..1200 {
        let schema = if rng.index(4) == 0 {
            random_json(&mut rng, 3)
        } else {
            random_schema(&mut rng, 2)
        };
        let mut value = random_json(&mut rng, 3);
        let result = validate_with_defaults(&schema, &mut value);
        if let Err(error) = result {
            assert_eq!(error.code, "input/invalid");
            assert!(!error.message.trim().is_empty());
        }
        // JSON values remain serializable after default insertion.
        assert!(serde_json::to_string(&value).is_ok());
    }
}

#[test]
fn schema_validator_boundaries_and_defaults() {
    let mut value = json!({});
    let schema = json!({
        "type": "object",
        "properties": {
            "title": { "type": "string", "minLength": 1, "maxLength": 4 },
            "count": { "type": "integer", "minimum": 1, "maximum": 10, "default": 3 },
            "date": { "type": ["string", "null"], "format": "date" },
            "id": { "type": "string", "format": "uuid" },
            "items": { "type": "array", "items": { "type": "boolean" } }
        },
        "required": ["title"],
        "additionalProperties": false
    });
    let error = validate_with_defaults(&schema, &mut value).unwrap_err();
    assert_eq!(error.code, "input/invalid");
    assert_eq!(error.field.as_deref(), Some("title"));
    assert_eq!(error.details.as_ref().unwrap()["pointer"], "/title");

    let mut value = json!({
        "title": "ok",
        "date": "2024-02-29",
        "id": "00000000-0000-0000-0000-000000000001",
        "items": [true, false]
    });
    validate_with_defaults(&schema, &mut value).unwrap();
    assert_eq!(value["count"], 3, "default is inserted");

    for (field, bad_value) in [
        ("title", json!("")),
        ("title", json!("too long")),
        ("title", json!("漢字🙂")), // 3 chars, within maxLength 4
        ("count", json!(0)),
        ("count", json!(1.5)),
        ("count", json!("3")),
        ("date", json!("2026-02-29")),
        ("id", json!("not-a-uuid")),
        ("items", json!([true, "false"])),
    ] {
        let mut candidate = value.clone();
        candidate[field] = bad_value;
        let result = validate_with_defaults(&schema, &mut candidate);
        let expected_ok = field == "title" && candidate["title"] == json!("漢字🙂");
        assert_eq!(
            result.is_ok(),
            expected_ok,
            "field `{field}` value {:?}",
            candidate[field]
        );
    }

    let mut extra = value.clone();
    extra["bogus"] = json!(1);
    let error = validate_with_defaults(&schema, &mut extra).unwrap_err();
    assert_eq!(error.details.as_ref().unwrap()["pointer"], "/bogus");

    // Non-object schemas are accepted as no-ops, matching the manifest subset.
    for schema in [
        json!(null),
        json!([]),
        json!("string"),
        json!({"type": "unknown"}),
    ] {
        let mut any = json!({ "a": [1, 2, 3] });
        assert!(validate_with_defaults(&schema, &mut any).is_ok());
    }
    // Array item validation and nested pointers.
    let mut array = json!({ "items": [{ "title": "" }] });
    let nested = json!({
        "type": "object",
        "properties": {
            "items": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": { "title": { "type": "string", "minLength": 1 } },
                    "required": ["title"]
                }
            }
        }
    });
    let error = validate_with_defaults(&nested, &mut array).unwrap_err();
    assert_eq!(error.details.as_ref().unwrap()["pointer"], "/items/0/title");
}
