use super::*;

const VALID: &str = r##"{
    "version": 1,
    "name": "Example",
    "background": "#2E3440",
    "text": "#ECEFF4",
    "muted_text": "#7b88a1",
    "week_numbers": "#88C0D0",
    "today": "#5E81AC",
    "selected": "#434C5E",
    "border": "#4C566A",
    "font": "Segoe UI Variable",
    "corner_radius": 8
}"##;

/// A color of the shared vectors.
fn color(value: &str) -> Rgb {
    let [_, r, g, b] = u32::from_str_radix(&value[1..], 16).unwrap().to_be_bytes();
    Rgb::new(r, g, b)
}

fn file(name: &str) -> ThemeFileName {
    ThemeFileName::new(name).unwrap()
}

/// `VALID` with one field replaced, added or (with `None`) removed.
fn with(field: &str, value: Option<serde_json::Value>) -> Vec<u8> {
    let mut document: serde_json::Value = serde_json::from_str(VALID).unwrap();
    let object = document.as_object_mut().unwrap();
    match value {
        Some(value) => object.insert(field.into(), value),
        None => object.remove(field),
    };
    serde_json::to_vec(&document).unwrap()
}

#[test]
fn a_valid_file_is_read_and_font_and_radius_are_optional() {
    let theme = parse(VALID.as_bytes()).unwrap();
    assert_eq!(theme.name, "Example");
    assert_eq!(theme.colors.background, Rgb::new(0x2E, 0x34, 0x40));
    assert_eq!(theme.colors.muted_text, Rgb::new(0x7B, 0x88, 0xA1));
    assert_eq!(theme.font.as_deref(), Some("Segoe UI Variable"));
    assert_eq!(theme.corner_radius, Some(8));
    let mut bom = b"\xEF\xBB\xBF".to_vec();
    bom.extend_from_slice(VALID.as_bytes());
    assert_eq!(parse(&bom), Ok(theme));
    for field in ["font", "corner_radius"] {
        assert!(parse(&with(field, None)).is_ok(), "{field}");
    }
    for radius in [0, 12] {
        let bytes = with("corner_radius", Some(radius.into()));
        assert_eq!(parse(&bytes).unwrap().corner_radius, Some(radius));
    }
}

#[test]
fn invalid_files_are_refused_with_a_reason() {
    use ThemeError::*;
    for field in [
        "version",
        "name",
        "background",
        "text",
        "muted_text",
        "week_numbers",
        "today",
        "selected",
        "border",
    ] {
        assert_eq!(
            parse(&with(field, None)),
            Err(Fields),
            "{field} is required"
        );
    }
    for field in ["background", "border"] {
        for value in ["2E3440", "#2E344", "#2E34400", "#GGGGGG", "#+12345", "red"] {
            assert_eq!(
                parse(&with(field, Some(value.into()))),
                Err(Color(field)),
                "{value}"
            );
        }
    }
    for version in [0, 2, 99] {
        assert_eq!(parse(&with("version", Some(version.into()))), Err(Version));
    }
    // A newer file is called that, whatever else changed.
    assert_eq!(parse(br#"{"version":2,"palettes":[]}"#), Err(Version));
    for name in ["", " x", "x\n", &"a".repeat(NAME_MAX + 1)] {
        assert_eq!(parse(&with("name", Some(name.into()))), Err(Name));
    }
    assert!(parse(&with("name", Some("a".repeat(NAME_MAX).into()))).is_ok());
    for font in ["", "a\u{0}", &"a".repeat(FONT_MAX + 1)] {
        assert_eq!(parse(&with("font", Some(font.into()))), Err(Font));
    }
    assert_eq!(
        parse(&with("corner_radius", Some(13.into()))),
        Err(CornerRadius)
    );
    for radius in [
        serde_json::json!(-1),
        serde_json::json!(2.5),
        serde_json::json!("8"),
        serde_json::Value::Null,
    ] {
        assert_eq!(parse(&with("corner_radius", Some(radius))), Err(Fields));
    }
    assert_eq!(
        parse(&with("font", Some(serde_json::Value::Null))),
        Err(Fields)
    );
    assert_eq!(parse(&with("image", Some("x.png".into()))), Err(Fields));
    let repeated = VALID.replacen('{', r##"{"text":"#000000","##, 1);
    assert_eq!(parse(repeated.as_bytes()), Err(Fields));
    let repeated = VALID.replacen('{', r#"{"version":1,"#, 1);
    assert_eq!(parse(repeated.as_bytes()), Err(Fields));
    for bytes in [b"".as_slice(), b"{", b"not json", &[0xFF, 0xFE, 0x7B, 0x00]] {
        assert_eq!(parse(bytes), Err(NotJson), "{bytes:?}");
    }
    assert_eq!(parse(b"[]"), Err(Fields));
}

#[test]
fn oversized_missing_and_irregular_files_are_refused() {
    let directory = tempfile::tempdir().unwrap();
    let folder = directory.path().join("themes");
    assert_eq!(load(&folder, &file("a.json")), Err(ThemeError::Missing));
    fs::create_dir(&folder).unwrap();
    assert_eq!(load(&folder, &file("a.json")), Err(ThemeError::Missing));
    let mut padded = VALID.as_bytes().to_vec();
    padded.resize(MAX_BYTES as usize, b' ');
    fs::write(folder.join("a.json"), &padded).unwrap();
    assert!(load(&folder, &file("a.json")).is_ok());
    padded.push(b' ');
    fs::write(folder.join("a.json"), &padded).unwrap();
    assert_eq!(load(&folder, &file("a.json")), Err(ThemeError::TooLarge));
    fs::create_dir(folder.join("b.json")).unwrap();
    assert_eq!(load(&folder, &file("b.json")), Err(ThemeError::NotAFile));
}

#[cfg(unix)]
#[test]
fn links_are_not_followed() {
    use std::os::unix::fs::symlink;
    let directory = tempfile::tempdir().unwrap();
    let folder = directory.path().join("themes");
    fs::create_dir(&folder).unwrap();
    fs::write(directory.path().join("outside.json"), VALID).unwrap();
    symlink(directory.path().join("outside.json"), folder.join("a.json")).unwrap();
    assert_eq!(load(&folder, &file("a.json")), Err(ThemeError::NotAFile));
    assert_eq!(
        scan(&folder).broken,
        [("a.json".to_owned(), ThemeError::NotAFile)]
    );
    // A themes folder that is itself a link is not used at all.
    fs::remove_file(folder.join("a.json")).unwrap();
    fs::write(folder.join("a.json"), VALID).unwrap();
    let linked = directory.path().join("linked");
    symlink(&folder, &linked).unwrap();
    assert_eq!(load(&linked, &file("a.json")), Err(ThemeError::NotAFile));
    assert_eq!(scan(&linked), Scan::default());
}

#[test]
fn a_scan_is_sorted_bounded_and_keeps_broken_files_apart() {
    let directory = tempfile::tempdir().unwrap();
    let folder = directory.path();
    assert_eq!(scan(&folder.join("none")), Scan::default());
    fs::write(folder.join("b.json"), VALID).unwrap();
    fs::write(folder.join("a.JSON"), VALID).unwrap();
    fs::write(folder.join("c.json"), "no").unwrap();
    fs::write(folder.join("notes.txt"), "not a theme").unwrap();
    fs::write(folder.join(".hidden.json"), VALID).unwrap();
    let found = scan(folder);
    let listed: Vec<_> = found.themes.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(listed, ["a.JSON", "b.json"]);
    assert_eq!(
        found.broken,
        [
            (".hidden.json".to_owned(), ThemeError::FileName),
            ("c.json".to_owned(), ThemeError::NotJson),
        ]
    );
    assert!(!found.more);
    for index in 0..MAX_FILES {
        fs::write(folder.join(format!("m{index:03}.json")), VALID).unwrap();
    }
    let found = scan(folder);
    assert_eq!(found.themes.len() + found.broken.len(), MAX_FILES);
    assert!(found.more);
}

#[test]
fn every_built_in_theme_is_readable() {
    for theme in BuiltInTheme::ALL {
        let colors = built_in(theme);
        assert_eq!(colors.hard_to_read(), Vec::<&str>::new(), "{theme:?}");
        let c = colors.calendar_colors();
        let readable = |surface, text, at_least: f64, what: &str| {
            let ratio = contrast_ratio(surface, text);
            assert!(ratio >= at_least, "{theme:?} {what}: {ratio:.2}");
        };
        readable(c.background, c.text, 7.0, "normal and button text");
        readable(c.background, c.muted_text, READABLE, "muted");
        readable(c.background, c.week_numbers, READABLE, "week numbers");
        readable(c.background, c.today, READABLE, "today");
        readable(c.selected, c.selected_text, READABLE, "selected");
        readable(c.hover, c.text, READABLE, "text under the pointer");
        readable(c.hover, c.muted_text, READABLE, "muted under the pointer");
        readable(c.hover, c.today, READABLE, "today under the pointer");
        assert_ne!(c.hover, c.background, "{theme:?} shows the pointer");
    }
    let names: Vec<_> = BuiltInTheme::ALL.map(BuiltInTheme::name).into();
    assert_eq!(names, ["Harbor", "Paper", "Forest", "Plum"]);
}

#[test]
fn derived_colors_stay_readable_whatever_the_theme_says() {
    let levels = [0, 64, 119, 128, 160, 255];
    let grey = |v| Rgb::new(v, v, v);
    for background in levels {
        for text in levels {
            for selected in levels {
                let colors = ThemeColors {
                    background: grey(background),
                    text: grey(text),
                    muted_text: grey(text),
                    week_numbers: grey(text),
                    today: grey(text),
                    selected: grey(selected),
                    border: grey(text),
                }
                .calendar_colors();
                assert!(
                    contrast_ratio(colors.selected, colors.selected_text) >= READABLE,
                    "{background} {text} {selected}"
                );
                if contrast_ratio(colors.background, colors.text) >= READABLE {
                    assert!(contrast_ratio(colors.hover, colors.text) >= READABLE);
                }
            }
        }
    }
}

#[test]
fn hard_to_read_text_is_named() {
    let colors = parse(VALID.as_bytes()).unwrap().colors;
    assert_eq!(colors.hard_to_read(), ["muted text", "today"]);
    let white_on_white = ThemeColors {
        text: Rgb::new(255, 255, 255),
        background: Rgb::new(250, 250, 250),
        ..built_in(BuiltInTheme::Paper)
    };
    assert_eq!(white_on_white.hard_to_read(), ["text"]);
}

fn style_of(
    theme: &mut OpeningTheme,
    choice: &CalendarTheme,
    system: SystemAppearance,
    result: Option<Result<ThemeDocument, ThemeError>>,
    log: &mut Vec<String>,
) -> CalendarStyle {
    theme.style(
        choice,
        system,
        |_| result.expect("this opening must not read a file"),
        |line| log.push(line.to_owned()),
    )
}

#[test]
fn following_windows_and_built_ins_read_nothing() {
    let mut log = Vec::new();
    for system in [SystemAppearance::Light, SystemAppearance::Dark] {
        let style = style_of(
            &mut OpeningTheme::default(),
            &CalendarTheme::FollowWindows,
            system,
            None,
            &mut log,
        );
        assert_eq!(style, CalendarColors::for_windows(system).into());
        let plum = style_of(
            &mut OpeningTheme::default(),
            &CalendarTheme::BuiltIn(BuiltInTheme::Plum),
            system,
            None,
            &mut log,
        );
        assert_eq!(plum, built_in(BuiltInTheme::Plum).calendar_colors().into());
    }
    assert!(log.is_empty());
}

#[test]
fn a_file_is_read_once_per_opening_and_high_contrast_wins() {
    use SystemAppearance::{Dark, HighContrast, Light};
    let choice = CalendarTheme::File(file("a.json"));
    let document = parse(VALID.as_bytes()).unwrap();
    let high = HighContrast {
        background: Rgb::new(0, 0, 0),
        foreground: Rgb::new(255, 255, 0),
    };
    let mut log = Vec::new();
    let mut theme = OpeningTheme::default();
    // High contrast from the start: the system's two colors, and no file read.
    let style = style_of(&mut theme, &choice, high, None, &mut log);
    assert_eq!(style, CalendarColors::for_windows(high).into());
    let first = style_of(
        &mut theme,
        &choice,
        Dark,
        Some(Ok(document.clone())),
        &mut log,
    );
    assert_eq!(first.colors, document.colors.calendar_colors());
    assert_eq!(first.font.as_deref(), Some("Segoe UI Variable"));
    assert_eq!(first.corner_radius, Some(8));
    // Midnight, a theme change, high contrast on and off: no second read.
    assert_eq!(style_of(&mut theme, &choice, Light, None, &mut log), first);
    style_of(&mut theme, &choice, high, None, &mut log);
    assert_eq!(style_of(&mut theme, &choice, Dark, None, &mut log), first);
    // Another applied choice is read; the next opening reads again.
    let other = CalendarTheme::File(file("b.json"));
    style_of(&mut theme, &other, Dark, Some(Ok(document)), &mut log);
    assert!(log.is_empty());
}

#[test]
fn a_theme_that_cannot_be_read_follows_windows_and_is_logged_once_without_names() {
    let directory = tempfile::tempdir().unwrap();
    let folder = directory.path().join("secret-folder");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("secret-name.json"), r#"{"secret-field":1}"#).unwrap();
    let choice = CalendarTheme::File(file("secret-name.json"));
    let mut theme = OpeningTheme::default();
    let mut log = Vec::new();
    for system in [SystemAppearance::Dark, SystemAppearance::Light] {
        let style = theme.style(
            &choice,
            system,
            |name| load(&folder, name),
            |line| log.push(line.to_owned()),
        );
        assert_eq!(style, CalendarColors::for_windows(system).into());
    }
    assert_eq!(
        log,
        [
            "calendar theme not used, following Windows: a field is missing, unknown or \
          repeated, or has the wrong kind of value"
        ]
    );
    for error in [
        ThemeError::Missing,
        ThemeError::Unreadable(io::ErrorKind::PermissionDenied),
        ThemeError::Color("border"),
    ] {
        assert!(!fallback_message(error).contains("secret"));
    }
}

#[test]
fn the_settings_list_names_themes_and_keeps_a_broken_choice() {
    let directory = tempfile::tempdir().unwrap();
    let folder = directory.path();
    fs::write(folder.join("one.json"), VALID).unwrap();
    fs::write(folder.join("two.json"), VALID).unwrap();
    fs::write(
        folder.join("harbor.json"),
        with("name", Some("harbor".into())),
    )
    .unwrap();
    let found = scan(folder);
    let chosen = CalendarTheme::File(file("two.json"));
    let list = menu(Some(&found), &chosen);
    let labels: Vec<_> = list
        .entries
        .iter()
        .map(|(label, _)| label.as_str())
        .collect();
    assert_eq!(
        labels,
        [
            "Follow Windows",
            "Harbor",
            "Paper",
            "Forest",
            "Plum",
            "harbor (harbor.json)",
            "Example (one.json)",
            "Example (two.json)",
        ]
    );
    assert_eq!(list.selected, 7);

    // Before the folder is read only the fixed choices and the saved one show.
    let unread = menu(None, &chosen);
    assert_eq!(unread.entries.len(), 6);
    assert_eq!(unread.entries[unread.selected].0, "two.json");
    let gone = CalendarTheme::File(file("gone.json"));
    let list = menu(Some(&found), &gone);
    assert_eq!(list.entries[list.selected].0, "gone.json (cannot be used)");
    assert_eq!(menu(None, &CalendarTheme::FollowWindows).selected, 0);
}

#[test]
fn settings_says_what_is_wrong_and_warns_about_contrast() {
    let directory = tempfile::tempdir().unwrap();
    let folder = directory.path();
    fs::write(folder.join("faint.json"), VALID).unwrap();
    let found = scan(folder);
    let installed = |_: &str| true;
    let chosen = |name| CalendarTheme::File(file(name));
    assert_eq!(
        notice(Some(&found), &chosen("faint.json"), installed),
        (
            "Hard to read on its background: muted text, today.".to_owned(),
            true
        )
    );
    assert_eq!(
        notice(Some(&found), &chosen("gone.json"), installed).0,
        "This theme cannot be used: the file is missing. The calendar follows Windows."
    );
    let quiet = (
        "Windows high contrast always replaces the theme.".to_owned(),
        false,
    );
    assert_eq!(
        notice(Some(&found), &CalendarTheme::FollowWindows, installed),
        quiet
    );
    assert_eq!(notice(None, &chosen("gone.json"), installed), quiet);

    let mut readable: serde_json::Value = serde_json::from_str(VALID).unwrap();
    readable["muted_text"] = "#C0C8D8".into();
    readable["today"] = "#A0C4F0".into();
    fs::write(folder.join("faint.json"), readable.to_string()).unwrap();
    let found = scan(folder);
    assert_eq!(
        notice(Some(&found), &chosen("faint.json"), installed),
        quiet
    );
    assert!(
        notice(Some(&found), &chosen("faint.json"), |_| false)
            .0
            .contains("font is not installed")
    );

    fs::write(folder.join("bad.json"), "{").unwrap();
    fs::write(folder.join("worse.json"), "{").unwrap();
    let found = scan(folder);
    assert_eq!(
        notice(Some(&found), &CalendarTheme::FollowWindows, installed).0,
        "bad.json cannot be used: it is not valid JSON. (1 more file cannot be used.)"
    );
    assert_eq!(
        notice(Some(&found), &chosen("worse.json"), installed).0,
        "This theme cannot be used: it is not valid JSON. The calendar follows Windows."
    );
}

#[test]
fn the_example_in_the_documentation_is_a_usable_theme() {
    let page = include_str!("../../../../../docs/calendar-themes.md");
    let example = page
        .split_once("```json")
        .and_then(|(_, rest)| rest.split_once("```"))
        .map(|(example, _)| example)
        .unwrap();
    let theme = parse(example.as_bytes()).unwrap();
    assert_eq!(theme.colors.hard_to_read(), Vec::<&str>::new());
}

/// The website's theme editor follows the same rules; both are tested against
/// these examples (`site/src/scripts/theme.js`).
mod shared_examples {
    use super::*;
    use serde_json::Value;

    const VECTORS: &str = include_str!("../../../tests/fixtures/theme-vectors.json");

    fn list(section: &str) -> Vec<Value> {
        let vectors: Value = serde_json::from_str(VECTORS).unwrap();
        let list = vectors[section].as_array().unwrap().clone();
        assert!(!list.is_empty(), "{section}");
        list
    }

    fn text(value: &Value) -> &str {
        value.as_str().unwrap()
    }

    /// The bytes of an example: its text or its hexadecimal, padded with spaces.
    fn bytes(example: &Value) -> Vec<u8> {
        let mut bytes = match example["hex"].as_str() {
            Some(hex) => (0..hex.len())
                .step_by(2)
                .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
                .collect(),
            None => text(&example["file"]).as_bytes().to_vec(),
        };
        if let Some(length) = example["pad_to"].as_u64() {
            bytes.resize(usize::try_from(length).unwrap(), b' ');
        }
        bytes
    }

    fn colors(value: &Value) -> ThemeColors {
        let of = |field| color(text(&value[field]));
        ThemeColors {
            background: of("background"),
            text: of("text"),
            muted_text: of("muted_text"),
            week_numbers: of("week_numbers"),
            today: of("today"),
            selected: of("selected"),
            border: of("border"),
        }
    }

    fn document(value: &Value) -> ThemeDocument {
        ThemeDocument {
            name: text(&value["name"]).to_owned(),
            colors: colors(value),
            font: value["font"].as_str().map(str::to_owned),
            corner_radius: value["corner_radius"]
                .as_u64()
                .map(|radius| u8::try_from(radius).unwrap()),
        }
    }

    /// The category the website gives the same refusal.
    fn category(error: ThemeError) -> String {
        match error {
            ThemeError::TooLarge => "too-large".into(),
            ThemeError::NotJson => "not-json".into(),
            ThemeError::Fields => "fields".into(),
            ThemeError::Version => "version".into(),
            ThemeError::Name => "name".into(),
            ThemeError::Color(field) => format!("color:{field}"),
            ThemeError::Font => "font".into(),
            ThemeError::CornerRadius => "corner-radius".into(),
            other => panic!("not about the contents: {other}"),
        }
    }

    fn assert_colors(colors: ThemeColors, example: &Value) {
        let about = example["about"].as_str().or(example["name"].as_str());
        let derived = colors.calendar_colors();
        let expected = |field| color(text(&example[field]));
        assert_eq!(
            derived.selected_text,
            expected("selected_text"),
            "{about:?}"
        );
        assert_eq!(derived.hover, expected("hover"), "{about:?}");
        let hard: Vec<_> = example["hard_to_read"]
            .as_array()
            .unwrap()
            .iter()
            .map(text)
            .collect();
        assert_eq!(colors.hard_to_read(), hard, "{about:?}");
    }

    #[test]
    fn valid_files_are_read_alike() {
        for example in list("valid") {
            let about = &example["about"];
            assert_eq!(
                parse(&bytes(&example)),
                Ok(document(&example["theme"])),
                "{about}"
            );
        }
    }

    #[test]
    fn invalid_files_are_refused_alike() {
        for example in list("invalid") {
            let about = &example["about"];
            let error = parse(&bytes(&example)).expect_err(text(about));
            assert_eq!(category(error), text(&example["reason"]), "{about}");
        }
    }

    #[test]
    fn the_files_the_website_writes_are_usable() {
        for example in list("written") {
            assert_eq!(
                parse(text(&example["file"]).as_bytes()),
                Ok(document(&example["theme"])),
                "{}",
                example["about"]
            );
        }
    }

    #[test]
    fn derived_colors_and_warnings_are_the_same() {
        for example in list("derived") {
            assert_colors(colors(&example["colors"]), &example);
        }
    }

    #[test]
    fn the_built_in_themes_are_the_same() {
        let examples = list("built_in");
        assert_eq!(examples.len(), BuiltInTheme::ALL.len());
        for (theme, example) in BuiltInTheme::ALL.into_iter().zip(examples) {
            assert_eq!(theme.name(), text(&example["name"]));
            assert_eq!(built_in(theme), colors(&example["colors"]), "{theme:?}");
            assert_colors(built_in(theme), &example);
        }
    }

    #[test]
    fn file_names_are_judged_alike() {
        for example in list("download_names") {
            let name = text(&example["file"]);
            assert!(ThemeFileName::new(name).is_some(), "{name}");
        }
        let vectors: Value = serde_json::from_str(VECTORS).unwrap();
        for (kind, usable) in [("accept", true), ("reject", false)] {
            for name in vectors["file_names"][kind].as_array().unwrap() {
                let name = text(name);
                assert_eq!(ThemeFileName::new(name).is_some(), usable, "{name:?}");
            }
        }
    }
}

fn custom(name: &str) -> CustomTheme {
    let colors = ["#112233"; 7];
    CustomTheme::new(
        name.into(),
        colors,
        Some("A \"quoted\" \\ font".into()),
        Some(3),
    )
    .unwrap()
}

#[test]
fn a_file_name_from_a_link_is_plain_and_bounded() {
    for (name, stem) in [
        ("Ocean", "ocean"),
        ("My Harbor!", "my-harbor"),
        ("../../Windows\\System32", "windows-system32"),
        ("C:\\x:stream", "c-x-stream"),
        ("trailing. . .", "trailing"),
        (".hidden", "hidden"),
        ("..", "theme"),
        ("<>|?*\"", "theme"),
        ("CON", "con-theme"),
        ("nul", "nul-theme"),
        ("com1", "com1-theme"),
        ("LPT\u{b9}", "lpt\u{b9}-theme"),
        ("Ab\u{202e}nosj", "ab-nosj"),
        ("\u{65e5}\u{672c}", "\u{65e5}\u{672c}"),
    ] {
        assert_eq!(file_stem(name), stem, "{name:?}");
    }
    for name in ["x".repeat(48), "\u{130}".repeat(48), "a ".repeat(24)] {
        let stem = file_stem(&name);
        assert!(
            stem.chars().count() <= STEM_MAX && !stem.ends_with('-'),
            "{stem}"
        );
        assert!(ThemeFileName::new(&format!("{stem}-99.json")).is_some());
    }
}

#[test]
fn saving_never_overwrites_and_reuses_what_says_the_same() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("themes");
    let theme = custom("Ocean");
    let first = save(&folder, &theme).unwrap();
    assert_eq!((first.file.as_str(), first.created), ("ocean.json", true));
    assert_eq!(load(&folder, &first.file).unwrap(), theme.clone().into());
    let again = save(&folder, &theme).unwrap();
    assert_eq!((again.file.as_str(), again.created), ("ocean.json", false));

    // A taken name, whatever is in it, stays as it is.
    fs::write(folder.join("plain.json"), "mine").unwrap();
    fs::create_dir(folder.join("plain-2.json")).unwrap();
    let other = save(&folder, &custom("Plain")).unwrap();
    assert_eq!((other.file.as_str(), other.created), ("plain-3.json", true));
    assert_eq!(
        fs::read_to_string(folder.join("plain.json")).unwrap(),
        "mine"
    );

    // The same theme under the user's own file name is found.
    fs::rename(folder.join("ocean.json"), folder.join("Favourite.json")).unwrap();
    assert_eq!(
        save(&folder, &theme).unwrap().file.as_str(),
        "Favourite.json"
    );
}

#[test]
fn a_folder_that_cannot_hold_a_theme_is_said_without_names() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("themes");
    fs::write(&folder, "a file").unwrap();
    let error = save(&folder, &custom("Ocean")).unwrap_err();
    let message = save_message(error);
    assert!(message.starts_with("The theme file could not be written ("));
    assert!(!message.contains("themes/") && !message.contains("ocean"));
    assert_eq!(fs::read_to_string(&folder).unwrap(), "a file");
}
