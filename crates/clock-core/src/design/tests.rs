use super::*;
use crate::template::APP_PREFIX;
use proptest::prelude::*;
use serde_json::Value;

/// The website (`site/src/scripts/template.js`) runs the same vectors in
/// `scripts/template-editor.test.mjs`, so the two implementations cannot drift.
const VECTORS: &str = include_str!("../../tests/fixtures/share-link-vectors.json");

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

fn design(value: &Value) -> SharedDesign {
    let calendar = &value["calendar"];
    let hidden = |name: &str| {
        calendar["hide"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == name)
    };
    let theme = match text(&calendar["theme"]) {
        "follow" => SharedTheme::FollowWindows,
        "custom" => {
            let custom = &calendar["custom"];
            SharedTheme::Custom(
                CustomTheme::new(
                    text(&custom["name"]).into(),
                    COLOR_FIELDS.map(|field| text(&custom[field])),
                    custom["font"].as_str().map(Into::into),
                    custom["corner_radius"].as_u64(),
                )
                .unwrap(),
            )
        }
        id => SharedTheme::BuiltIn(
            BuiltInTheme::ALL
                .into_iter()
                .find(|theme| theme.id() == id)
                .unwrap(),
        ),
    };
    let options = CalendarOptions {
        view: CalendarView::from_stored(text(&calendar["view"])).unwrap_or_default(),
        spacing: CalendarSpacing::from_stored(text(&calendar["spacing"])).unwrap_or_default(),
        hide_today: hidden("today"),
        hide_selected_day: hidden("selected"),
        hide_week_numbers: hidden("weeks"),
    };
    let font = u8::try_from(value["font"].as_u64().unwrap()).unwrap();
    let clock = ClockTemplate::new(text(&value["format"]), font).unwrap();
    SharedDesign::new(clock, Some(SharedCalendar { options, theme })).unwrap()
}

#[test]
fn rust_and_website_agree_on_version_2_links() {
    let vectors: Value = serde_json::from_str(VECTORS).unwrap();
    for case in vectors["accept"].as_array().unwrap() {
        let about = text(&case["about"]);
        let link = text(&case["link"]);
        let expected = design(&case["design"]);
        assert_eq!(
            SharedDesign::from_link(link).as_ref(),
            Ok(&expected),
            "{about}"
        );
        let written = case["written"].as_str().unwrap_or(link);
        assert_eq!(expected.app_link(), written, "{about}");
        let web = written.replacen(
            &format!("{APP_PREFIX}v="),
            &format!("{WEB_PREFIX}template="),
            1,
        );
        assert_eq!(expected.share_link(), web, "{about}");
        assert_eq!(SharedDesign::from_link(&web), Ok(expected), "{about}");
    }
    for case in vectors["reject"].as_array().unwrap() {
        let about = text(&case["about"]);
        let expected = match case["error"].as_str() {
            None => TemplateError::Invalid,
            Some("too-many-lines") => TemplateError::TooManyLines,
            Some("too-long") => TemplateError::TooLong,
            Some("link-too-long") => TemplateError::LinkTooLong,
            Some(other) => panic!("unknown error {other}"),
        };
        assert_eq!(
            SharedDesign::from_link(text(&case["link"])),
            Err(expected),
            "{about}"
        );
    }
}

#[test]
fn the_app_does_not_open_version_2_yet() {
    let vectors: Value = serde_json::from_str(VECTORS).unwrap();
    for case in vectors["accept"].as_array().unwrap() {
        assert_eq!(
            ClockTemplate::from_link(text(&case["link"])),
            Err(TemplateError::Invalid),
            "{}",
            case["about"]
        );
    }
}

#[test]
fn version_1_links_carry_no_calendar() {
    let clock = ClockTemplate::new("%H:%M", 12).unwrap();
    let design = SharedDesign::new(clock.clone(), None).unwrap();
    assert_eq!(design.app_link(), clock.app_link());
    assert_eq!(design.share_link(), clock.share_link());
    for link in [design.app_link(), design.share_link()] {
        assert_eq!(SharedDesign::from_link(&link), Ok(design.clone()));
    }
}

/// Text that theme and format rules accept, with what a link has to encode.
fn name(longest: usize) -> impl Strategy<Value = String> {
    proptest::string::string_regex(&format!("[^\\p{{Cc}}]{{1,{longest}}}"))
        .unwrap()
        .prop_filter("no space at either end", |name| name == name.trim())
}

fn any_theme() -> impl Strategy<Value = SharedTheme> {
    let custom = (
        name(48),
        proptest::array::uniform7(any::<[u8; 3]>()),
        proptest::option::of(name(64)),
        proptest::option::of(0u64..=12),
    )
        .prop_map(|(name, colors, font, radius)| {
            let colors = colors.map(|[r, g, b]| format!("#{r:02x}{g:02x}{b:02x}"));
            let colors = colors.each_ref().map(String::as_str);
            SharedTheme::Custom(CustomTheme::new(name, colors, font, radius).unwrap())
        });
    prop_oneof![
        Just(SharedTheme::FollowWindows),
        proptest::sample::select(BuiltInTheme::ALL.to_vec()).prop_map(SharedTheme::BuiltIn),
        custom,
    ]
}

fn any_calendar() -> impl Strategy<Value = SharedCalendar> {
    (
        proptest::sample::select(CalendarView::ALL.to_vec()),
        proptest::sample::select(CalendarSpacing::ALL.to_vec()),
        any::<[bool; 3]>(),
        any_theme(),
    )
        .prop_map(|(view, spacing, hide, theme)| SharedCalendar {
            options: CalendarOptions {
                spacing,
                hide_today: hide[0],
                hide_selected_day: hide[1],
                hide_week_numbers: hide[2],
                view,
            },
            theme,
        })
}

proptest! {
    #[test]
    fn generated_designs_survive_both_link_forms(
        format in "(%H|%M|%-d|%B|%%| |:|&|=|#|\\+|é|日){1,24}(\n(%a|x)){0,1}",
        font in 6u8..=24,
        calendar in proptest::option::of(any_calendar()),
    ) {
        let clock = ClockTemplate::new(&format, font).unwrap();
        let design = SharedDesign::new(clock, calendar).unwrap();
        for link in [design.app_link(), design.share_link()] {
            prop_assert_eq!(SharedDesign::from_link(&link), Ok(design.clone()));
        }
    }
}
