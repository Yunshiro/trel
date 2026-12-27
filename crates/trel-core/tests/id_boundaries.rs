use serde_json::{json, Value};
use trel_core::{params, Date, Uuid};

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

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[(self.next() as usize) % items.len()]
    }
}

fn random_string(rng: &mut Rng, alphabet: &[&str], max_len: usize) -> String {
    let len = (rng.next() as usize) % (max_len + 1);
    let mut out = String::new();
    for _ in 0..len {
        out.push_str(rng.pick(alphabet));
    }
    out
}

#[test]
fn uuid_and_date_parsing_boundaries_do_not_panic_or_accept_garbage() {
    let uuid = Uuid::from_u128(0x0123_4567_89ab_cdef_fedc_ba98_7654_3210);
    assert_eq!(uuid.to_string(), "01234567-89ab-cdef-fedc-ba9876543210");
    assert_eq!(Uuid::parse_str(&uuid.to_string()), Some(uuid));
    assert_eq!(
        Uuid::parse_str("0123456789abcdeffedcba9876543210"),
        Some(uuid)
    );
    // Hyphens are ignored wherever they appear by the existing lenient parser.
    assert_eq!(
        Uuid::parse_str("----0123456789abcdeffedcba9876543210----"),
        Some(uuid)
    );
    for bad in [
        "",
        "00000000-0000-0000-0000-00000000000",
        "00000000-0000-0000-0000-0000000000000",
        "g0000000-0000-0000-0000-000000000000",
        "00000000-0000-0000-0000-00000000000\u{00e9}",
        "\u{1f642}",
        "00000000 0000 0000 0000 000000000000",
    ] {
        assert!(Uuid::parse_str(bad).is_none(), "uuid `{bad:?}` must fail");
    }
    // The parser requires 32 hex digits (after removing `-`), unlike hyphenated-only forms.
    assert!(Uuid::parse_str("00000000-0000-0000-0000-000000000001").is_some());
    assert!(serde_json::from_str::<Uuid>("\"not-a-uuid\"").is_err());
    assert_eq!(
        serde_json::from_str::<Uuid>("\"01234567-89ab-cdef-fedc-ba9876543210\"").unwrap(),
        uuid
    );
    assert_eq!(
        serde_json::to_string(&uuid).unwrap(),
        "\"01234567-89ab-cdef-fedc-ba9876543210\""
    );

    for (year, month, day, valid) in [
        (2024, 2, 29, true),
        (2026, 2, 29, false),
        (1900, 2, 29, false),
        (2000, 2, 29, true),
        (2026, 4, 30, true),
        (2026, 4, 31, false),
        (2026, 12, 31, true),
        (2026, 13, 1, false),
        (2026, 0, 1, false),
        (2026, 1, 0, false),
    ] {
        assert_eq!(
            Date::new(year, month, day).is_some(),
            valid,
            "{year}-{month}-{day}"
        );
    }
    let leap = Date::parse("2024-02-29").unwrap();
    assert_eq!(leap.to_string(), "2024-02-29");
    assert_eq!(Date::parse(&leap.to_string()), Some(leap));
    assert_eq!((leap.year(), leap.month(), leap.day()), (2024, 2, 29));
    assert!(Date::parse("2024-02-29").unwrap() < Date::parse("2024-03-01").unwrap());
    for bad in [
        "",
        "2026-1-01",
        "2026-01-1",
        "2026/01/01",
        "2026-13-01",
        "2026-00-01",
        "2026-01-00",
        "2026-02-30",
        "10000-01-01",
        "2026-01-01 ",
        " 2026-01-01",
        "2026-01-0\u{0661}",
        "\u{1f642}2026-01",
    ] {
        assert!(Date::parse(bad).is_none(), "date `{bad:?}` must fail");
    }
    assert!(serde_json::from_str::<Date>("\"2026-02-29\"").is_err());
    assert_eq!(
        serde_json::from_str::<Date>("\"2024-02-29\"").unwrap(),
        leap
    );
}

#[test]
fn deterministic_fuzz_of_uuid_and_date_parsers_never_panics() {
    let alphabet = [
        "0",
        "1",
        "9",
        "a",
        "f",
        "A",
        "F",
        "g",
        "-",
        " ",
        "/",
        ":",
        ".",
        "_",
        "\0",
        "\n",
        "\t",
        "\u{00e9}",
        "\u{0661}",
        "\u{1f642}",
        "<",
        ">",
    ];
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for _ in 0..800 {
        let input = random_string(&mut rng, &alphabet, 60);
        if let Some(parsed) = Uuid::parse_str(&input) {
            assert_eq!(parsed.to_string().len(), 36);
            assert_eq!(Uuid::parse_str(&parsed.to_string()), Some(parsed));
        }
        if let Some(date) = Date::parse(&input) {
            let text = date.to_string();
            assert_eq!(text.len(), 10);
            assert_eq!(Date::parse(&text), Some(date));
            assert!((1..=12).contains(&date.month()));
            assert!((1..=31).contains(&date.day()));
        }
    }
}

#[test]
fn param_helpers_reject_arbitrary_json_without_panicking() {
    let alphabet = ["title", "id", "date", "flag", "other"];
    let mut rng = Rng(0x1234_5678_9abc_def0);
    let values = [
        Value::Null,
        json!(true),
        json!(42),
        json!(-1.5),
        json!("2026-12-25"),
        json!("00000000-0000-0000-0000-000000000001"),
        json!([]),
        json!({}),
        json!([1, "x", null]),
    ];
    for _ in 0..200 {
        let mut map = serde_json::Map::new();
        for _ in 0..3 {
            let key = rng.pick(&alphabet);
            map.insert(
                key.to_string(),
                values[(rng.next() as usize) % values.len()].clone(),
            );
        }
        let input = Value::Object(map);
        for key in alphabet {
            let _ = params::req_str(&input, key);
            let _ = params::opt_str(&input, key);
            let _ = params::req_uuid(&input, key);
            let _ = params::opt_uuid(&input, key);
            let _ = params::req_uuid_list(&input, key);
            let _ = params::opt_uuid_list(&input, key);
            let _ = params::opt_bool(&input, key);
            let _ = params::opt_bool_patch(&input, key);
            let _ = params::req_date(&input, key);
            let _ = params::opt_date(&input, key);
            let _ = params::opt_date_patch(&input, key);
            let _ = params::req_enum(&input, key, |s| Some(s.to_string()), "any string");
            let _ = params::opt_enum(&input, key, |s| Some(s.to_string()), "any string");
            let _ = params::opt_enum_patch(&input, key, |s| Some(s.to_string()), "any string");
        }
    }
    // Non-object inputs are treated as missing fields, not panics.
    for value in [Value::Null, json!([]), json!("x"), json!(1)] {
        assert_eq!(
            params::req_str(&value, "title").unwrap_err().code,
            "input/invalid"
        );
        assert!(params::opt_str(&value, "title").unwrap().is_none());
    }
}
