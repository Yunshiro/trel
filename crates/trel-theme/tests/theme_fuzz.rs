use std::collections::BTreeSet;

use trel_theme::{tokens, tokens_dark, Theme, ThemeError, COMPONENT_PROPERTIES, COMPONENT_TARGETS};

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
        assert!(upper > 0);
        (self.next() as usize) % upper
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }
}

const STANDALONE_BASE: &str = r##"
[color]
canvas = "#FFFFFF"
subtle = "#FAFAFA"
hover = "#F5F5F5"
ink = "#171717"
secondary = "#666666"
muted = "#8F8F8F"
hairline = "#EAEAEA"
strong = "#D4D4D4"
btn_bg = "#171717"
btn_ink = "#FFFFFF"
btn_hover = "#383838"
accent_dot = "#0070F3"
[font]
display = "'Geist', sans-serif"
body = "'Geist', sans-serif"
mono = "ui-monospace, monospace"
[radius]
sm = 6
md = 8
lg = 12
[space]
xs = 4
sm = 8
md = 12
lg = 16
xl = 24
[shadow]
whisper = "0 1px 2px rgba(0, 0, 0, 0.03)"
dialog = "0 1px 2px rgba(0, 0, 0, 0.03), 0 16px 40px rgba(23, 23, 23, 0.08)"
focus_halo = "0 0 0 3px rgba(23, 23, 23, 0.08)"
[motion]
duration_fast = 150
duration_base = 220
spring_stiffness = 240
spring_damping = 28
ease = "cubic-bezier(0.2, 0.8, 0.2, 1)"
"##;

const SAFE_STRING_VALUES: &[&str] = &[
    "#FF5500",
    "#abc",
    "10px",
    "0 0 12px rgba(0, 0, 0, 0.4)",
    "'Geist', sans-serif",
    "cubic-bezier(0.2, 0.8, 0.2, 1)",
    "clamp(2.25rem, 5.5vw, 4rem)",
    "calc(var(--space-sm) + 1px)",
    "linear-gradient(90deg, #000 0%, #fff 100%)",
    "rgba(0, 0, 0, 0.5)",
    "none",
    "currentColor",
    "var(--trel-brand, #000)",
];

const MALICIOUS_STRING_VALUES: &[&str] = &[
    "</style><script>alert(1)</script>",
    "red; display: none",
    "red}",
    "{ color: red",
    "a\\b",
    "line\nbreak",
    "nul\u{0000}",
    "url(https://evil.example/x)",
    "URL (https://evil.example/x)",
    "image-set(\"https://evil.example/x\" 1x)",
    "IMAGE-SET (\"x\" 1x)",
    "-webkit-image-set(\"x\" 1x)",
    "cross-fade(url(a), url(b), 50%)",
    "CROSS-FADE (linear-gradient(red, blue) 50%, none)",
    "image(\"x.png\")",
    "src(\"x.woff2\")",
    "expression(alert(1))",
    "EXPRESSION (alert(1))",
    "@import \"https://evil.example/x.css\"",
    "@ import \"x.css\"",
    "javascript:alert(1)",
    "vbscript:alert(1)",
    "data:image/png;base64,AAAA",
    "https://evil.example/x.png",
    "//evil.example/x.png",
    "/* comment */",
    "url/*x*/(x)",
    "\\75 rl(https://evil.example/x)",
    "http:/ /evil.example",
    "\"",
    "'",
    "\"unterminated",
    "'unterminated",
    "rgba(0, 0, 0, 1",
    "red)",
    "calc(1px]",
    "x)",
    "safe\u{0001}value",
    "\u{007f}",
    "\u{00a0}",
    "é",
    "🙂",
];

const SCALAR_VALUES: &[&str] = &["0", "1", "-1", "16", "999", "600001", "1.5", "true", "[]"];

const CSS_VAR_KEYS: &[&str] = &[
    "brand",
    "Brand",
    "_Private",
    "brand-color",
    "brand_color",
    "space2",
];

const INVALID_CSS_VAR_KEYS: &[&str] = &[
    "1bad",
    "-bad",
    "",
    "bad name",
    "bad;",
    "bad}",
    "a/b",
    "a=b",
    "url(x)",
    "é",
    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
];

const INVALID_COMPONENT_KEYS: &[&str] = &[
    "unknown",
    "Button",
    "bad key",
    "button;color",
    "button}",
    "input.select",
    "page/../button",
    "",
];

const INVALID_COMPONENT_PROPERTIES: &[&str] = &[
    "not_a_property",
    "Background",
    "border-color",
    "background; color",
    "content",
    "font-family",
    "bad prop",
    "url",
    "",
];

fn token_keys_for(section: &str) -> &'static [&'static str] {
    match section {
        "color" => &[
            "canvas",
            "subtle",
            "hover",
            "ink",
            "secondary",
            "muted",
            "hairline",
            "strong",
            "btn_bg",
            "btn_ink",
            "btn_hover",
            "accent_dot",
            "accent_ink",
            "video",
            "unknown",
            "Canvas",
        ],
        "font" => &["display", "body", "mono", "unknown"],
        "radius" => &["sm", "md", "lg", "xl", "unknown"],
        "space" => &["xs", "sm", "md", "lg", "xl", "xxs", "2xl", "3xl", "unknown"],
        "shadow" => &[
            "whisper",
            "dialog",
            "focus_halo",
            "toast",
            "tooltip",
            "float",
            "drawer",
            "drawer_left",
            "sheet",
            "knob",
            "unknown",
        ],
        "motion" => &[
            "duration_fast",
            "duration_base",
            "spring_stiffness",
            "spring_damping",
            "ease",
            "unknown",
        ],
        "effect" => &[
            "accent_halo",
            "accent_soft",
            "focus_ring",
            "scrim",
            "inverse_muted",
            "spinner_track",
            "spinner_inverse",
            "ink_soft",
            "unknown",
        ],
        _ => &[],
    }
}

fn toml_string(value: &str) -> String {
    let mut out = String::from("\"");
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if ch.is_control() => {
                let code = ch as u32;
                if code <= 0xFFFF {
                    out.push_str(&format!("\\u{code:04X}"));
                } else {
                    out.push_str(&format!("\\U{code:08X}"));
                }
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn choose_string(rng: &mut Rng, safe: &[String], malicious: &[String]) -> String {
    if rng.below(10) < 7 {
        safe[rng.below(safe.len())].clone()
    } else {
        malicious[rng.below(malicious.len())].clone()
    }
}

fn choose_key<'a>(rng: &mut Rng, valid: &[&'a str], invalid: &[&'a str]) -> &'a str {
    if rng.below(10) < 8 {
        valid[rng.below(valid.len())]
    } else {
        invalid[rng.below(invalid.len())]
    }
}

fn assert_safe_declaration_value(context: &str, value: &str) {
    assert!(!value.trim().is_empty(), "empty value in {context}");
    assert!(
        !value
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, ';' | '{' | '}' | '<' | '>' | '\\')),
        "unsafe character in {context} value `{value}`"
    );
    assert!(
        !value.contains("/*") && !value.contains("*/"),
        "comment in {context} value `{value}`"
    );
    let mut quote: Option<char> = None;
    let mut stack: Vec<char> = Vec::new();
    for ch in value.chars() {
        match quote {
            Some(open) => {
                if ch == open {
                    quote = None;
                }
            }
            None => match ch {
                '\'' | '"' => quote = Some(ch),
                '(' => stack.push('('),
                '[' => stack.push('['),
                ')' => assert_eq!(
                    stack.pop(),
                    Some('('),
                    "unbalanced `)` in {context} value `{value}`"
                ),
                ']' => assert_eq!(
                    stack.pop(),
                    Some('['),
                    "unbalanced `]` in {context} value `{value}`"
                ),
                _ => {}
            },
        }
    }
    assert!(
        quote.is_none(),
        "unclosed quote in {context} value `{value}`"
    );
    assert!(
        stack.is_empty(),
        "unclosed bracket in {context} value `{value}`"
    );
}

fn assert_css_has_no_injection(context: &str, css: &str) {
    let lower = css.to_ascii_lowercase();
    for forbidden in [
        "<",
        ">",
        "url(",
        "image-set(",
        "-webkit-image-set(",
        "cross-fade(",
        "image(",
        "src(",
        "expression(",
        "@import",
        "javascript:",
        "vbscript:",
        "data:",
        "://",
        "//",
        "/*",
        "*/",
        "\\",
    ] {
        assert!(
            !lower.contains(forbidden),
            "output {context} contains `{forbidden}`: {css}"
        );
    }
    for ch in css.chars() {
        assert!(
            ch == '\n' || !ch.is_control(),
            "output {context} contains control character U+{:04X}: {css:?}",
            ch as u32
        );
    }
}

fn is_valid_emitted_var_name(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("--") else {
        return false;
    };
    if rest.is_empty() || rest.len() > 80 {
        return false;
    }
    let mut chars = rest.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
}

fn assert_variable_block(
    css: &str,
    header: &str,
    expect_color_scheme: bool,
    context: &str,
) -> BTreeSet<String> {
    let mut lines = css.lines();
    let expected_header = format!("{header} {{");
    assert_eq!(
        lines.next(),
        Some(expected_header.as_str()),
        "bad header in {context}"
    );
    let mut names = BTreeSet::new();
    let mut color_scheme = false;
    let mut closed = false;
    for line in lines {
        assert!(!closed, "content after closing brace in {context}: {line}");
        if line == "}" {
            closed = true;
            continue;
        }
        let rest = line
            .strip_prefix("  ")
            .unwrap_or_else(|| panic!("unexpected indentation in {context}: `{line}`"));
        assert!(!rest.is_empty(), "empty declaration in {context}");
        if rest == "color-scheme: dark;" {
            assert!(
                !color_scheme,
                "duplicate color-scheme declaration in {context}"
            );
            color_scheme = true;
            continue;
        }
        assert!(
            !rest.starts_with("color-scheme:"),
            "unexpected color-scheme declaration in {context}: `{rest}`"
        );
        let (name, tail) = rest
            .split_once(": ")
            .unwrap_or_else(|| panic!("bad declaration in {context}: `{rest}`"));
        assert!(
            is_valid_emitted_var_name(name),
            "invalid variable name `{name}` in {context}"
        );
        let value = tail
            .strip_suffix(';')
            .unwrap_or_else(|| panic!("missing `;` in {context}: `{rest}`"));
        assert_safe_declaration_value(&format!("{context} {name}"), value);
        assert!(
            names.insert(name.to_string()),
            "duplicate variable `{name}` in {context}"
        );
    }
    assert!(closed, "missing closing brace in {context}");
    assert_eq!(
        color_scheme, expect_color_scheme,
        "color-scheme mismatch in {context}"
    );
    names
}

fn unwrap_media(css: &str, context: &str) -> String {
    let mut lines = css.lines();
    assert_eq!(
        lines.next(),
        Some("@media (prefers-color-scheme: dark) {"),
        "bad media header in {context}"
    );
    let mut inner = String::new();
    let mut closed = false;
    for line in lines {
        assert!(!closed, "content after media brace in {context}: {line}");
        if line == "}" {
            closed = true;
            continue;
        }
        let rest = line
            .strip_prefix("  ")
            .unwrap_or_else(|| panic!("unexpected media indentation in {context}: `{line}`"));
        inner.push_str(rest);
        inner.push('\n');
    }
    assert!(closed, "missing media closing brace in {context}");
    inner
}

fn component_selectors(scoped: bool) -> Vec<String> {
    COMPONENT_TARGETS
        .iter()
        .map(|(_, selector)| {
            if scoped {
                selector
                    .split(',')
                    .map(|part| format!("body.trel--dark {}", part.trim()))
                    .collect::<Vec<_>>()
                    .join(", ")
            } else {
                (*selector).to_string()
            }
        })
        .collect()
}

fn assert_component_block(css: &str, scoped: bool, context: &str) {
    if css.is_empty() {
        return;
    }
    assert!(
        css.ends_with("}\n"),
        "component output must end with closed rule in {context}: {css}"
    );
    let selectors = component_selectors(scoped);
    let properties: Vec<&str> = COMPONENT_PROPERTIES
        .iter()
        .map(|(_, property)| *property)
        .collect();
    let mut lines = css.lines();
    let mut rules = 0;
    while let Some(line) = lines.next() {
        let selector = line
            .strip_suffix(" {")
            .unwrap_or_else(|| panic!("expected selector block in {context}, got `{line}`"));
        assert!(
            !selector.starts_with(' '),
            "indented selector in {context}: `{selector}`"
        );
        assert!(
            selectors.iter().any(|allowed| allowed == selector),
            "unexpected component selector `{selector}` in {context}"
        );
        let mut declarations = 0;
        let mut closed = false;
        for property_line in lines.by_ref() {
            if property_line == "}" {
                closed = true;
                break;
            }
            let rest = property_line.strip_prefix("  ").unwrap_or_else(|| {
                panic!("unexpected component line `{property_line}` in {context}")
            });
            let (property, tail) = rest
                .split_once(": ")
                .unwrap_or_else(|| panic!("bad component declaration `{rest}` in {context}"));
            assert!(
                properties.contains(&property),
                "unexpected component property `{property}` in {context}"
            );
            let value = tail
                .strip_suffix(';')
                .unwrap_or_else(|| panic!("missing `;` in {context}: `{rest}`"));
            assert_safe_declaration_value(&format!("{context} {selector} {property}"), value);
            declarations += 1;
        }
        assert!(closed, "unclosed component rule `{selector}` in {context}");
        assert!(
            declarations > 0,
            "empty component rule `{selector}` in {context}"
        );
        rules += 1;
    }
    assert!(
        rules > 0,
        "component output should contain rules in {context}"
    );
}

fn assert_css_is_safe(theme: &Theme) {
    let light = theme.css_variables();
    assert_css_has_no_injection("css_variables", &light);
    let light_names = assert_variable_block(&light, ":root", false, "css_variables");
    for (name, _) in tokens() {
        assert!(
            light_names.contains(name),
            "light CSS missing token `{name}`"
        );
    }

    let dark = theme.css_variables_dark();
    assert_css_has_no_injection("css_variables_dark", &dark);
    let dark_names = assert_variable_block(&dark, "body.trel--dark", true, "css_variables_dark");
    for (name, _) in tokens_dark() {
        assert!(dark_names.contains(name), "dark CSS missing token `{name}`");
    }

    let dark_media = theme.css_variables_dark_media();
    assert_css_has_no_injection("css_variables_dark_media", &dark_media);
    let dark_media_inner = unwrap_media(&dark_media, "css_variables_dark_media");
    let dark_media_names =
        assert_variable_block(&dark_media_inner, ":root", true, "css_variables_dark_media");
    assert_eq!(
        dark_media_names, dark_names,
        "dark media variables differ from dark block"
    );

    let scoped = theme.css_variables_scoped(".custom");
    assert_css_has_no_injection("css_variables_scoped", &scoped);
    let scoped_names = assert_variable_block(&scoped, ".custom", false, "css_variables_scoped");
    assert_eq!(
        scoped_names, light_names,
        "scoped light variables differ from :root"
    );

    let components = theme.css_components();
    assert_css_has_no_injection("css_components", &components);
    if !components.is_empty() {
        assert_component_block(&components, false, "css_components");
    }

    let dark_components = theme.css_components_dark();
    assert_css_has_no_injection("css_components_dark", &dark_components);
    if !dark_components.is_empty() {
        assert_component_block(&dark_components, true, "css_components_dark");
    }

    let dark_components_media = theme.css_components_dark_media();
    assert_css_has_no_injection("css_components_dark_media", &dark_components_media);
    if dark_components.is_empty() {
        assert!(
            dark_components_media.is_empty(),
            "dark media components emitted without dark component overrides"
        );
    } else {
        let inner = unwrap_media(&dark_components_media, "css_components_dark_media");
        assert_component_block(&inner, false, "css_components_dark_media");
    }
}

#[derive(Default)]
struct AcceptedExtensionCoverage {
    custom_variables: usize,
    dark_custom_variables: usize,
    component_overrides: usize,
    dark_component_overrides: usize,
    dark_token_overrides: usize,
    token_overrides: usize,
}

fn check_parse_result(
    result: Result<Theme, ThemeError>,
    label: &str,
    iteration: usize,
    accepted: &mut usize,
    rejected: &mut usize,
    coverage: &mut AcceptedExtensionCoverage,
) -> bool {
    match result {
        Ok(theme) => {
            *accepted += 1;
            assert_css_is_safe(&theme);
            if theme.css_variables().contains("--trel-") {
                coverage.custom_variables += 1;
            }
            if theme.css_variables_dark().contains("--trel-") {
                coverage.dark_custom_variables += 1;
            }
            if !theme.css_components().is_empty() {
                coverage.component_overrides += 1;
            }
            if !theme.css_components_dark().is_empty() {
                coverage.dark_component_overrides += 1;
            }
            if tokens_dark()
                .iter()
                .any(|(name, default)| theme.get_dark(name) != Some(*default))
            {
                coverage.dark_token_overrides += 1;
            }
            if tokens()
                .iter()
                .any(|(name, default)| theme.get(name) != Some(*default))
            {
                coverage.token_overrides += 1;
            }
            true
        }
        Err(error) => {
            *rejected += 1;
            assert!(
                !error.diagnostics.is_empty(),
                "{label} iteration {iteration}: empty diagnostics"
            );
            for diagnostic in &error.diagnostics {
                assert!(
                    !diagnostic.message.trim().is_empty(),
                    "{label} iteration {iteration}: empty diagnostic message"
                );
                assert!(
                    !diagnostic.message.contains('\0'),
                    "{label} iteration {iteration}: NUL in diagnostic message"
                );
            }
            assert!(
                !error.to_string().trim().is_empty(),
                "{label} iteration {iteration}: empty error display"
            );
            false
        }
    }
}

#[test]
fn deterministic_fuzz_of_theme_parsers_never_panics() {
    let alphabet = [
        "a",
        "color",
        "css",
        "component",
        "button",
        "input",
        "background",
        "border_color",
        "brand",
        "font",
        "radius",
        "space",
        "shadow",
        "motion",
        "canvas",
        "ink",
        "body",
        "sm",
        "md",
        "Dark",
        "CSS",
        "[",
        "]",
        "=",
        ".",
        "\"",
        "'",
        "#",
        "FFFFFF",
        "FF5500",
        "0",
        "1",
        "6",
        "-",
        ",",
        "\n",
        "\r\n",
        " ",
        "\t",
        "{",
        "}",
        ";",
        "<",
        ">",
        "\\",
        "extends",
        "light",
        "dark",
        "url",
        "url(",
        "URL (",
        "image-set(",
        "IMAGE-SET (",
        "src(",
        "cross-fade(",
        "://",
        "//",
        "http:",
        "data:",
        "/*",
        "*/",
        "@import",
        "@ import",
        "javascript:",
        "expression(",
        "!(",
        ")",
        "unknown",
        "bad_key",
        "\0",
        "\u{0001}",
        "\u{007f}",
        "\u{00a0}",
        "\u{00e9}",
        "\u{1f642}",
    ];
    let mut rng = Rng(0x0ddc_0ffe_e15e_beef);
    for iteration in 0..500 {
        let len = rng.below(80);
        let mut source = String::new();
        for _ in 0..len {
            source.push_str(rng.pick(&alphabet));
        }
        let standalone = Theme::from_toml(&source);
        let overrides = Theme::overrides_from_toml(&source);
        if let Ok(theme) = &standalone {
            assert_css_is_safe(theme);
        }
        if let Ok(theme) = &overrides {
            assert_css_is_safe(theme);
        }
        if let Err(error) = &standalone {
            assert!(!error.diagnostics.is_empty(), "iteration {iteration}");
            for diagnostic in &error.diagnostics {
                assert!(!diagnostic.message.trim().is_empty());
            }
            assert!(!error.to_string().is_empty());
        }
        if let Err(error) = &overrides {
            assert!(!error.diagnostics.is_empty(), "iteration {iteration}");
        }
    }
}

#[test]
fn deterministic_structured_theme_documents_stay_safe() {
    let sections = [
        "color", "font", "radius", "space", "shadow", "motion", "unknown",
    ];
    let keys = [
        "canvas",
        "subtle",
        "ink",
        "body",
        "display",
        "sm",
        "md",
        "duration_fast",
        "spring_damping",
        "ease",
        "bogus",
    ];
    let values = [
        "\"#FFFFFF\"",
        "\"#abc\"",
        "\"#12345678\"",
        "\"red\"",
        "\"#GGGGGG\"",
        "\"'Geist', sans-serif\"",
        "\"cubic-bezier(0.2, 0.8, 0.2, 1)\"",
        "\"0 1px 2px rgba(0,0,0,0.1)\"",
        "\"0 1px 2px; color: red\"",
        "\"</style><script>alert(1)</script>\"",
        "\"url(javascript:alert(1))\"",
        "\"a\\\\b\"",
        "\"line\\nbreak\"",
        "0",
        "1",
        "6",
        "-1",
        "999999999",
        "true",
        "[]",
        "\"\\u0000\"",
    ];
    let mut rng = Rng(0xfeed_face_cafe_babe);
    for _ in 0..400 {
        let mut source = String::new();
        if rng.next() % 2 == 0 {
            source.push_str("extends = \"light\"\n");
        } else if rng.next() % 4 == 0 {
            source.push_str("extends = \"dark\"\n");
        }
        let section_count = 1 + rng.below(4);
        for _ in 0..section_count {
            let section = rng.pick(&sections);
            source.push_str(&format!("[{section}]\n"));
            let key_count = rng.below(4);
            for _ in 0..key_count {
                let key = rng.pick(&keys);
                let value = rng.pick(&values);
                source.push_str(&format!("{key} = {value}\n"));
            }
        }
        if let Ok(theme) = Theme::from_toml(&source) {
            assert_css_is_safe(&theme);
        }
        if let Ok(theme) = Theme::overrides_from_toml(&source) {
            assert_css_is_safe(&theme);
        }
    }
}

#[test]
fn deterministic_extension_section_fuzz_never_emits_unsafe_css() {
    let safe_values: Vec<String> = SAFE_STRING_VALUES.iter().map(|v| toml_string(v)).collect();
    let malicious_values: Vec<String> = MALICIOUS_STRING_VALUES
        .iter()
        .map(|v| toml_string(v))
        .collect();
    let valid_components: Vec<&str> = COMPONENT_TARGETS.iter().map(|(key, _)| *key).collect();
    let valid_properties: Vec<&str> = COMPONENT_PROPERTIES.iter().map(|(key, _)| *key).collect();
    let dark_sections = [
        "color", "font", "radius", "space", "shadow", "motion", "effect", "unknown", "colors",
        "CSS",
    ];

    let mut rng = Rng(0x05ee_dc55_0e11_7e55);
    let mut accepted = 0;
    let mut rejected = 0;
    let mut standalone_accepted = 0;
    let mut overrides_accepted = 0;
    let mut coverage = AcceptedExtensionCoverage::default();

    for iteration in 0..900 {
        let mut source = String::new();
        let use_standalone = rng.below(3) == 0;
        if use_standalone {
            source.push_str(STANDALONE_BASE);
        } else {
            source.push_str("extends = \"light\"\n");
        }

        // [css]
        if rng.below(10) < 8 {
            source.push_str("[css]\n");
            for _ in 0..rng.below(3) {
                let key = choose_key(&mut rng, CSS_VAR_KEYS, INVALID_CSS_VAR_KEYS);
                let value = if rng.below(10) < 9 {
                    choose_string(&mut rng, &safe_values, &malicious_values)
                } else {
                    rng.pick(SCALAR_VALUES).to_string()
                };
                source.push_str(&format!("{} = {}\n", toml_string(key), value));
            }
        }

        // [dark.css]
        if rng.below(10) < 7 {
            source.push_str("[dark.css]\n");
            for _ in 0..rng.below(3) {
                let key = choose_key(&mut rng, CSS_VAR_KEYS, INVALID_CSS_VAR_KEYS);
                let value = if rng.below(10) < 9 {
                    choose_string(&mut rng, &safe_values, &malicious_values)
                } else {
                    rng.pick(SCALAR_VALUES).to_string()
                };
                source.push_str(&format!("{} = {}\n", toml_string(key), value));
            }
        }

        // [component.<key>]
        if rng.below(10) < 8 {
            let count = 1 + rng.below(2);
            let base = rng.below(valid_components.len());
            for offset in 0..count {
                let key = if rng.below(10) < 8 {
                    valid_components[(base + offset) % valid_components.len()]
                } else {
                    rng.pick(INVALID_COMPONENT_KEYS)
                };
                source.push_str(&format!("[component.{}]\n", toml_string(key)));
                for _ in 0..rng.below(3) {
                    let property =
                        choose_key(&mut rng, &valid_properties, INVALID_COMPONENT_PROPERTIES);
                    let value = if rng.below(10) < 9 {
                        choose_string(&mut rng, &safe_values, &malicious_values)
                    } else {
                        rng.pick(SCALAR_VALUES).to_string()
                    };
                    source.push_str(&format!("{} = {}\n", toml_string(property), value));
                }
            }
        }

        // [dark.component.<key>]
        if rng.below(10) < 7 {
            let count = 1 + rng.below(2);
            let base = rng.below(valid_components.len());
            for offset in 0..count {
                let key = if rng.below(10) < 8 {
                    valid_components[(base + offset) % valid_components.len()]
                } else {
                    rng.pick(INVALID_COMPONENT_KEYS)
                };
                source.push_str(&format!("[dark.component.{}]\n", toml_string(key)));
                for _ in 0..rng.below(3) {
                    let property =
                        choose_key(&mut rng, &valid_properties, INVALID_COMPONENT_PROPERTIES);
                    let value = if rng.below(10) < 9 {
                        choose_string(&mut rng, &safe_values, &malicious_values)
                    } else {
                        rng.pick(SCALAR_VALUES).to_string()
                    };
                    source.push_str(&format!("{} = {}\n", toml_string(property), value));
                }
            }
        }

        // [dark.<section>] token overrides
        if rng.below(10) < 8 {
            if rng.below(2) == 0 {
                // Known-good dark token override to guarantee accepted coverage.
                match rng.below(4) {
                    0 => source.push_str("[dark.color]\ncanvas = \"#050505\"\n"),
                    1 => source.push_str("[dark.radius]\nmd = 10\n"),
                    2 => source.push_str("[dark.space]\n\"3xl\" = 60\n"),
                    _ => source.push_str("[dark.motion]\nduration_fast = 120\n"),
                }
            } else {
                let section = rng.pick(&dark_sections);
                source.push_str(&format!("[dark.{}]\n", toml_string(section)));
                let keys = token_keys_for(section);
                for _ in 0..rng.below(3) {
                    let key = if keys.is_empty() || rng.below(10) < 8 {
                        if keys.is_empty() {
                            "unknown"
                        } else {
                            keys[rng.below(keys.len())]
                        }
                    } else {
                        "bogus"
                    };
                    let value = if rng.below(10) < 7 {
                        choose_string(&mut rng, &safe_values, &malicious_values)
                    } else {
                        rng.pick(SCALAR_VALUES).to_string()
                    };
                    source.push_str(&format!("{} = {}\n", toml_string(key), value));
                }
            }
        }

        // Also mutate ordinary token sections in the presence of extensions.
        if rng.below(10) < 4 {
            let section = rng.pick(&[
                "color", "font", "radius", "space", "shadow", "motion", "effect",
            ]);
            source.push_str(&format!("[{section}]\n"));
            let keys = token_keys_for(section);
            let key = keys[rng.below(keys.len())];
            let value = if rng.below(10) < 6 {
                choose_string(&mut rng, &safe_values, &malicious_values)
            } else {
                rng.pick(SCALAR_VALUES).to_string()
            };
            source.push_str(&format!("{} = {}\n", toml_string(key), value));
        }

        let standalone_ok = check_parse_result(
            Theme::from_toml(&source),
            "standalone",
            iteration,
            &mut accepted,
            &mut rejected,
            &mut coverage,
        );
        if standalone_ok {
            standalone_accepted += 1;
        }
        let overrides_ok = check_parse_result(
            Theme::overrides_from_toml(&source),
            "overrides",
            iteration,
            &mut accepted,
            &mut rejected,
            &mut coverage,
        );
        if overrides_ok {
            overrides_accepted += 1;
        }
    }

    assert!(accepted > 0, "extension fuzz accepted no themes");
    assert!(rejected > 0, "extension fuzz rejected no themes");
    assert!(
        standalone_accepted > 0,
        "extension fuzz accepted no standalone themes"
    );
    assert!(
        overrides_accepted > 0,
        "extension fuzz accepted no override themes"
    );
    assert!(
        coverage.custom_variables > 0,
        "extension fuzz never accepted [css] variables"
    );
    assert!(
        coverage.dark_custom_variables > 0,
        "extension fuzz never accepted [dark.css] variables"
    );
    assert!(
        coverage.component_overrides > 0,
        "extension fuzz never accepted [component.*] overrides"
    );
    assert!(
        coverage.dark_component_overrides > 0,
        "extension fuzz never accepted [dark.component.*] overrides"
    );
    assert!(
        coverage.dark_token_overrides > 0,
        "extension fuzz never accepted [dark.*] token overrides"
    );
    assert!(
        coverage.token_overrides > 0,
        "extension fuzz never accepted light token overrides"
    );
}

#[test]
fn unbalanced_delimiters_in_extension_values_are_rejected() {
    let sections = [
        ("css", "brand", "/css/brand"),
        ("dark.css", "brand", "/dark/css/brand"),
        (
            "component.button",
            "background",
            "/component/button/background",
        ),
        (
            "dark.component.button",
            "background",
            "/dark/component/button/background",
        ),
    ];
    let unbalanced = [
        "\"unterminated",
        "'unterminated",
        "rgba(0, 0, 0, 1",
        "red)",
        "calc(1px]",
        "x]",
        "(((",
        "var(--x",
        "\"mismatched'",
        "[a)",
    ];
    for (section, key, pointer) in sections {
        for value in unbalanced {
            let source = format!(
                "extends = \"light\"\n[{section}]\n{} = {}\n",
                toml_string(key),
                toml_string(value)
            );
            for result in [
                Theme::from_toml(&source),
                Theme::overrides_from_toml(&source),
            ] {
                let error = match result {
                    Ok(_) => panic!("section [{section}] accepted unbalanced value `{value}`"),
                    Err(error) => error,
                };
                assert!(
                    error.diagnostics.iter().any(|diagnostic| {
                        diagnostic.pointer == pointer && diagnostic.message.contains("unsafe")
                    }),
                    "section [{section}] value `{value}` diagnostics: {:?}",
                    error.diagnostics
                );
            }
        }
    }
}

#[test]
fn balanced_delimiters_in_extension_values_are_accepted() {
    let sections = [
        ("css", "brand"),
        ("dark.css", "brand"),
        ("component.button", "background"),
        ("dark.component.button", "background"),
    ];
    let balanced = [
        "rgba(0, 0, 0, 1)",
        "calc(var(--space-sm) + 1px)",
        "'Geist', sans-serif",
        "linear-gradient(90deg, #000, #fff)",
        "[not-a-url]",
    ];
    for (section, key) in sections {
        for value in balanced {
            let source = format!(
                "extends = \"light\"\n[{section}]\n{} = {}\n",
                toml_string(key),
                toml_string(value)
            );
            let theme = Theme::overrides_from_toml(&source)
                .unwrap_or_else(|error| panic!("{section} rejected `{value}`: {error}"));
            assert_css_is_safe(&theme);
        }
    }
}

fn assert_extension_boundary_rejected(source: &str) {
    let standalone = Theme::from_toml(source);
    let overrides = Theme::overrides_from_toml(source);
    assert!(
        standalone.is_err(),
        "standalone accepted unsafe extension document: {source:?}"
    );
    assert!(
        overrides.is_err(),
        "overrides accepted unsafe extension document: {source:?}"
    );
    for error in [standalone.unwrap_err(), overrides.unwrap_err()] {
        assert!(!error.diagnostics.is_empty(), "{source:?}");
        for diagnostic in &error.diagnostics {
            assert!(!diagnostic.message.trim().is_empty());
        }
        assert!(!error.to_string().trim().is_empty());
    }
}

#[test]
fn theme_boundary_documents_are_rejected_without_panicking() {
    for source in [
        "extends =",
        "[color",
        "[color]\ncanvas = \"#FFFFFF\"\n[color]\nink = \"#000000\"\n",
        "extends = \"light\"\n[color]\ncanvas = \"#FFFFFF\"\ncanvas = \"#000000\"\n",
        "extends = \"light\"\n[color]\ncanvas = \"#FFFFFF\\u0000\"\n",
        "extends = \"light\"\n[shadow]\nwhisper = \"url(https://evil.example)\"\n",
        "extends = \"light\"\n[font]\ndisplay = \"</style><script>alert(1)</script>\"\n",
        "extends = \"light\"\n[radius]\nsm = 1.5\n",
        "extends = \"light\"\n[radius]\nsm = -1\n",
        "extends = \"light\"\n[motion]\nduration_fast = 600001\n",
        "extends = \"light\"\n[motion]\nspring_damping = 1000001\n",
        "extends = \"light\"\n[color]\ncanvas = \"#FFFFFF\"\n[color.extra]\nx = 1\n",
    ] {
        assert_extension_boundary_rejected(source);
    }

    for source in [
        "extends = \"light\"\n[css]\nbrand = \"url(https://evil.example/x)\"\n",
        "extends = \"light\"\n[css]\nbrand = \"image-set(\\\"x\\\" 1x)\"\n",
        "extends = \"light\"\n[css]\nbrand = \"image-set (\\\"x\\\" 1x)\"\n",
        "extends = \"light\"\n[css]\nbrand = \"red; display: none\"\n",
        "extends = \"light\"\n[css]\nbrand = \"</style><script>alert(1)</script>\"\n",
        "extends = \"light\"\n[css]\nbrand = \"//evil.example/x\"\n",
        "extends = \"light\"\n[css]\nbrand = \"data:text/css,x\"\n",
        "extends = \"light\"\n[css]\nbrand = \"@ import \\\"x.css\\\"\"\n",
        "extends = \"light\"\n[css]\nbrand = \"safe\\u0001value\"\n",
        "extends = \"light\"\n[css]\nbrand = \"a\\\\b\"\n",
        "extends = \"light\"\n[css]\n\"bad name\" = \"#FF5500\"\n",
        "extends = \"light\"\n[css]\n\"1bad\" = \"#FF5500\"\n",
        "extends = \"light\"\n[css]\nbrand = \"\\\"unterminated\"\n",
        "extends = \"light\"\n[dark.css]\nbrand = \"IMAGE-SET (\\\"x\\\" 1x)\"\n",
        "extends = \"light\"\n[dark.css]\nbrand = \"cross-fade(url(a), url(b), 50%)\"\n",
        "extends = \"light\"\n[dark.css]\nbrand = \"rgba(0, 0, 0, 1\"\n",
        "extends = \"light\"\n[component.button]\nbackground = \"url(https://evil.example/x)\"\n",
        "extends = \"light\"\n[component.button]\nbackground = \"red; display: none\"\n",
        "extends = \"light\"\n[component.button]\nnot_a_property = \"#FF5500\"\n",
        "extends = \"light\"\n[component.unknown]\nbackground = \"#FF5500\"\n",
        "extends = \"light\"\n[component.button]\nborder_color = 12\n",
        "extends = \"light\"\n[component.button]\nbackground = \"'unterminated\"\n",
        "extends = \"light\"\n[dark.component.button]\nbackground = \"image(\\\"x.png\\\")\"\n",
        "extends = \"light\"\n[dark.component.button]\nbackground = \"src(\\\"x.woff2\\\")\"\n",
        "extends = \"light\"\n[dark.component.button]\nbackground = \"calc(1px]\"\n",
        "extends = \"light\"\n[dark.component.button]\nunknown_property = \"#FF5500\"\n",
        "extends = \"light\"\n[dark.color]\ncanvas = \"red\"\n",
        "extends = \"light\"\n[dark.radius]\nmd = -2\n",
        "extends = \"light\"\n[dark.colors]\ncanvas = \"#000000\"\n",
        "extends = \"light\"\n[dark.css]\nbrand = \"\\\"unterminated\"\n",
    ] {
        assert_extension_boundary_rejected(source);
    }
}

#[test]
fn valid_boundary_documents_round_trip_and_are_safe() {
    let standalone = Theme::from_toml(
        r##"[color]
canvas = "#ffffff"
subtle = "#FAFAFA"
hover = "#f5f5f5"
ink = "#171717"
secondary = "#666666"
muted = "#8f8f8f"
hairline = "#eaeaea"
strong = "#d4d4d4"
btn_bg = "#171717"
btn_ink = "#ffffff"
btn_hover = "#383838"
accent_dot = "#0070f3"
[font]
display = "'Geist', sans-serif"
body = "'Geist', sans-serif"
mono = "ui-monospace, monospace"
[radius]
sm = 0
md = 999
lg = 12
[space]
xs = 0
sm = 8
md = 12
lg = 16
xl = 999
[shadow]
whisper = "none"
dialog = "0 0 0 1px #000"
focus_halo = "0 0 0 2px currentColor"
[motion]
duration_fast = 0
duration_base = 600000
spring_stiffness = 0
spring_damping = 1000000
ease = "linear"
"##,
    )
    .expect("boundary-valid standalone theme");
    assert_css_is_safe(&standalone);
    assert_eq!(standalone.get("--radius-sm"), Some("0px"));
    assert_eq!(standalone.get("--radius-md"), Some("999px"));
    assert_eq!(standalone.get("--motion-duration-base"), Some("600000ms"));
    assert_eq!(standalone.get("--motion-spring-damping"), Some("1000000"));

    let override_theme =
        Theme::overrides_from_toml("extends = \"light\"\r\n[color]\r\ncanvas = \"#ABCDEF\"\r\n")
            .expect("CRLF override theme");
    assert_css_is_safe(&override_theme);
    assert_eq!(override_theme.get("--bg-canvas"), Some("#ABCDEF"));
    assert_eq!(override_theme.get("--ink-primary"), Some("#171717"));

    // An empty override document inherits the full built-in light token set.
    let empty_override = Theme::overrides_from_toml("").expect("empty override");
    assert_eq!(empty_override, Theme::light());
    assert_css_is_safe(&empty_override);
}

#[test]
fn valid_extension_sections_emit_expected_and_safe_css() {
    let source = format!(
        "{STANDALONE_BASE}
[css]
brand = \"#FF5500\"
font_stack = \"'Geist', sans-serif\"
[dark.css]
brand = \"#33AAFF\"
[component.button]
background = \"#FF5500\"
border_radius = \"10px\"
[component.input]
border_color = \"rgba(0, 0, 255, 0.5)\"
[dark.component.button]
background = \"#33AAFF\"
[dark.color]
canvas = \"#050505\"
[dark.radius]
md = 10
"
    );
    let theme = Theme::from_toml(&source).expect("valid standalone extension theme");
    assert_css_is_safe(&theme);
    assert_eq!(theme.get_dark("--bg-canvas"), Some("#050505"));
    assert_eq!(theme.get_dark("--radius-md"), Some("10px"));
    assert!(theme.css_variables().contains("--trel-brand: #FF5500;"));
    assert!(theme
        .css_variables()
        .contains("--trel-font_stack: 'Geist', sans-serif;"));
    assert!(theme
        .css_variables_dark()
        .contains("--trel-brand: #33AAFF;"));
    assert!(!theme.css_variables_dark().contains("--trel-font_stack"));
    assert!(theme
        .css_components()
        .contains(".btn {\n  background: #FF5500;\n  border-radius: 10px;\n}\n"));
    assert!(theme
        .css_components()
        .contains(".input, .textarea, .select {\n  border-color: rgba(0, 0, 255, 0.5);\n}\n"));
    assert!(theme
        .css_components_dark()
        .contains("body.trel--dark .btn {\n  background: #33AAFF;\n}\n"));
    assert!(theme
        .css_components_dark_media()
        .contains("  .btn {\n    background: #33AAFF;\n  }"));

    let override_theme =
        Theme::overrides_from_toml(&source).expect("valid override extension theme");
    assert_css_is_safe(&override_theme);
    assert!(override_theme
        .css_variables()
        .contains("--trel-brand: #FF5500;"));
    assert!(override_theme
        .css_variables_dark()
        .contains("--trel-brand: #33AAFF;"));
    assert_eq!(override_theme.get_dark("--bg-canvas"), Some("#050505"));
}
