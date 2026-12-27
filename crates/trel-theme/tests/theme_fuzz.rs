use trel_theme::Theme;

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

fn assert_css_is_safe(theme: &Theme) {
    for css in [theme.css_variables(), theme.css_variables_dark()] {
        assert!(css.contains("--bg-canvas: "));
        assert!(!css.contains("<"), "accepted CSS contains `<`: {css}");
        assert!(!css.contains(">"), "accepted CSS contains `>`: {css}");
        assert!(!css.contains("url("), "accepted CSS contains url(: {css}");
        for forbidden in [
            "image-set(",
            "-webkit-image-set(",
            "cross-fade(",
            "image(",
            "src(",
            "://",
            "//",
        ] {
            assert!(
                !css.contains(forbidden),
                "accepted CSS contains `{forbidden}`: {css}"
            );
        }
        let body = css
            .split_once("{\n")
            .expect("css block opening")
            .1
            .strip_suffix("}\n")
            .expect("css block closing");
        for line in body.lines() {
            if line.starts_with("  color-scheme:") {
                continue;
            }
            let line = line.trim();
            assert!(line.starts_with("--"), "unexpected CSS line: {line}");
            let (name, value) = line.split_once(": ").expect("token separator");
            assert!(
                name.starts_with("--") && name.len() > 2,
                "bad token name: {name}"
            );
            let value = value.strip_suffix(';').expect("token terminator");
            assert!(!value.is_empty(), "empty value for {name}");
            assert!(
                !value.contains(';'),
                "injected declaration in {name}: {value}"
            );
            assert!(
                !value.contains('{') && !value.contains('}'),
                "block break in {name}"
            );
            assert!(!value.contains('\\'), "escape break in {name}");
            assert!(
                !value.chars().any(|ch| ch.is_control()),
                "control character in {name}"
            );
        }
        // Every accepted theme fills the same complete token set as the built-in light theme.
        let token_lines = body
            .lines()
            .filter(|line| line.trim_start().starts_with("--"))
            .count();
        let expected = Theme::light()
            .css_variables()
            .lines()
            .filter(|line| line.trim_start().starts_with("--"))
            .count();
        assert_eq!(token_lines, expected);
    }
}

#[test]
fn deterministic_fuzz_of_theme_parsers_never_panics() {
    let alphabet = [
        "a",
        "color",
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
        "[",
        "]",
        "=",
        "\"",
        "'",
        "#",
        "FFFFFF",
        "0",
        "1",
        "-",
        ".",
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
        "url(",
        "\0",
        "\u{00e9}",
        "\u{1f642}",
    ];
    let mut rng = Rng(0x0ddc_0ffe_e15e_beef);
    for iteration in 0..500 {
        let len = (rng.next() as usize) % 80;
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
            for diag in &error.diagnostics {
                assert!(!diag.message.trim().is_empty());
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
        let section_count = 1 + (rng.next() as usize) % 4;
        for _ in 0..section_count {
            let section = rng.pick(&sections);
            source.push_str(&format!("[{section}]\n"));
            let key_count = (rng.next() as usize) % 4;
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
        let standalone = Theme::from_toml(source);
        let overrides = Theme::overrides_from_toml(source);
        assert!(
            standalone.is_err(),
            "standalone accepted malformed/unsafe theme: {source:?}"
        );
        assert!(
            overrides.is_err(),
            "overrides accepted malformed/unsafe theme: {source:?}"
        );
        if let Err(error) = standalone {
            assert!(!error.diagnostics.is_empty());
            assert!(!error.to_string().is_empty());
        }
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
