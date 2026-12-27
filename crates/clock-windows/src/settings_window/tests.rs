use super::{
    paint::{Align, Cmd, list_metrics, paint, paint_popup},
    scene::{Kind, MINIMUM_SIZE, Measure, PREFERRED_SIZE, PageData, Scene, layout},
    session::{Effect, Host, PreviewTaskbar, Session},
    theme::{Appearance, Chrome, SystemColors},
    view::{Act, Key, Modifiers, View, place_list},
    *,
};
use crate::{
    preferences_store::{MemoryPreferencesStore, PreferenceSession},
    render::scale_dip,
    settings_model::{FitProblem, FitQuery, LayoutCheck, SettingsController},
    templates::SavedTemplate,
    theme::{Rgb, SystemAppearance},
    ui::ClientRect,
};
use clock_core::{CompiledFormat, FontColor, TextStyle, ValidatedPreferences};
use std::fmt::Write as _;
use time::OffsetDateTime;

/// Advance widths close to Segoe UI's, per font size.
struct Approximate {
    dpi: u32,
}
impl Approximate {
    fn size(&self, font: Font) -> i32 {
        scale_dip(font.size_dip(), self.dpi)
    }
    fn advance(c: char, font: Font) -> f64 {
        if font == Font::Mono {
            return 0.55;
        }
        let wide = match c {
            ' ' | '.' | ',' | ':' | ';' | '\'' | 'i' | 'l' | 'j' | 'I' => 0.26,
            'f' | 't' | 'r' | '(' | ')' | '-' => 0.35,
            'm' | 'M' | 'W' => 0.88,
            'w' => 0.72,
            '0'..='9' => 0.55,
            'A'..='Z' => 0.66,
            _ => 0.52,
        };
        if font.bold() { wide * 1.06 } else { wide }
    }
    fn wrap(&self, text: &str, font: Font, width: i32) -> Vec<String> {
        let mut lines = Vec::new();
        for paragraph in text.split('\n') {
            let mut line = String::new();
            for word in paragraph.split(' ') {
                let next = if line.is_empty() {
                    word.to_owned()
                } else {
                    format!("{line} {word}")
                };
                if !line.is_empty() && self.width(&next, font) > width {
                    lines.push(std::mem::replace(&mut line, word.to_owned()));
                } else {
                    line = next;
                }
            }
            lines.push(line);
        }
        lines
    }
}
impl Measure for Approximate {
    fn width(&self, text: &str, font: Font) -> i32 {
        let ems: f64 = text.chars().map(|c| Self::advance(c, font)).sum();
        (ems * f64::from(self.size(font))).ceil() as i32
    }
    fn line(&self, font: Font) -> i32 {
        (self.size(font) * 4 + 2) / 3
    }
    fn block(&self, text: &str, font: Font, width: i32) -> i32 {
        self.wrap(text, font, width).len() as i32 * self.line(font)
    }
}

struct FakeHost {
    now: OffsetDateTime,
    system: SystemAppearance,
    fit: Vec<FitProblem>,
    saved: Vec<SavedTemplate>,
    applied: Vec<ValidatedPreferences>,
    exited: bool,
    checks: u32,
}
impl Default for FakeHost {
    fn default() -> Self {
        Self {
            now: OffsetDateTime::parse(
                "2026-12-27T16:42:00+01:00",
                &time::format_description::well_known::Rfc3339,
            )
            .unwrap(),
            system: SystemAppearance::Light,
            fit: Vec::new(),
            saved: vec![SavedTemplate {
                name: "Work".into(),
                link: clock_core::template::ClockTemplate::new("%A %d", 12)
                    .unwrap()
                    .share_link(),
            }],
            applied: Vec::new(),
            exited: false,
            checks: 0,
        }
    }
}
impl LayoutCheck for FakeHost {
    fn check(
        &mut self,
        _: &CompiledFormat,
        _: u8,
        _: TextStyle,
        _: Option<&str>,
        _: FitQuery,
        _: OffsetDateTime,
    ) -> Vec<FitProblem> {
        self.checks += 1;
        self.fit.clone()
    }
    fn has_font(&mut self, family: &str) -> bool {
        family != "Missing Sans"
    }
}
impl Host for FakeHost {
    fn now(&mut self) -> OffsetDateTime {
        self.now
    }
    fn font_families(&mut self) -> Vec<String> {
        [
            "Arial",
            "Bahnschrift",
            "Calibri",
            "Cambria",
            "Consolas",
            "Segoe UI",
        ]
        .map(str::to_owned)
        .into()
    }
    fn saved_clocks(&mut self) -> Vec<SavedTemplate> {
        self.saved.clone()
    }
    fn preview_taskbar(&mut self) -> PreviewTaskbar {
        PreviewTaskbar {
            system: self.system,
            colors: None,
            slot: (80, 48),
        }
    }
    fn applied(&mut self, preferences: ValidatedPreferences) {
        self.applied.push(preferences);
    }
    fn exit(&mut self) {
        self.exited = true;
    }
}

type TestSession = Session<MemoryPreferencesStore>;

fn session(host: &mut FakeHost) -> TestSession {
    let store = MemoryPreferencesStore::default();
    Session::new(
        SettingsController::new(PreferenceSession::open(store)),
        host,
    )
}

fn px((width, height): (i32, i32), dpi: u32) -> (i32, i32) {
    (scale_dip(width, dpi), scale_dip(height, dpi))
}

fn scene_of(data: &PageData, size: (i32, i32), dpi: u32, scroll: i32) -> Scene {
    layout(data, px(size, dpi), dpi, scroll, &Approximate { dpi })
}

struct Window {
    host: FakeHost,
    session: TestSession,
    view: View,
    size: (i32, i32),
    dpi: u32,
}
impl Window {
    fn new() -> Self {
        let mut host = FakeHost::default();
        let session = session(&mut host);
        Self {
            host,
            session,
            view: View::default(),
            size: PREFERRED_SIZE,
            dpi: 96,
        }
    }
    fn data(&mut self) -> PageData {
        self.session.data(&mut self.host, self.view.page, self.dpi)
    }
    fn scene(&mut self) -> Scene {
        let data = self.data();
        scene_of(&data, self.size, self.dpi, self.view.scroll)
    }
    fn perform(&mut self, acts: Vec<Act>) -> Vec<Effect> {
        let mut effects = Vec::new();
        for act in acts {
            effects.extend(self.session.perform(&mut self.host, &self.view, act));
        }
        for effect in effects.clone() {
            if let Effect::OpenList {
                owner,
                items,
                selected,
            } = effect
            {
                self.view.open(owner, items, selected, 8);
            }
        }
        effects
    }
    fn key(&mut self, key: Key) -> Vec<Effect> {
        self.key_with(key, Modifiers::default())
    }
    fn key_with(&mut self, key: Key, modifiers: Modifiers) -> Vec<Effect> {
        let scene = self.scene();
        let (acts, _) = self.view.key(&scene, key, modifiers, 0);
        let effects = self.perform(acts);
        let scene = self.scene();
        self.view.settle(&scene);
        effects
    }
    fn click(&mut self, id: Id) -> Vec<Effect> {
        let scene = self.scene();
        self.view.reveal(&scene, id);
        let scene = self.scene();
        let rect = scene
            .visible(scene.widget(id).expect("widget"))
            .expect("shown");
        let (x, y) = ((rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2);
        self.view.pointer_down(&scene, x, y);
        let acts = self.view.pointer_up(&scene, x, y);
        self.perform(acts)
    }
}

const SHIFT: Modifiers = Modifiers {
    shift: true,
    ctrl: false,
    alt: false,
};
const CTRL: Modifiers = Modifiers {
    shift: false,
    ctrl: true,
    alt: false,
};
const ALT: Modifiers = Modifiers {
    shift: false,
    ctrl: false,
    alt: true,
};

#[test]
fn tab_goes_through_every_control_once_and_comes_back() {
    let mut w = Window::new();
    let start = w.view.focus;
    let mut seen = vec![start];
    for _ in 0..40 {
        w.key(Key::Tab);
        if w.view.focus == start {
            break;
        }
        seen.push(w.view.focus);
    }
    use Id::*;
    assert_eq!(
        seen,
        [
            Nav(Page::Clock),
            Exit,
            Format,
            StartFrom,
            Insert(0),
            Font,
            Size,
            Bold,
            Italic,
            Align(clock_core::TextAlignment::Center),
            TextColor,
            TextColorSwitch,
            Background,
            BackgroundSwitch,
            Reset,
            Ok,
            Cancel,
        ],
        "Apply is disabled until something changes"
    );
    w.view.focus = start;
    w.key_with(Key::Tab, SHIFT);
    assert_eq!(w.view.focus, Cancel, "Shift+Tab goes back");
}

#[test]
fn arrows_walk_pages_parts_and_choices_and_change_closed_lists() {
    let mut w = Window::new();
    w.key(Key::Down);
    assert_eq!(
        (w.view.focus, w.view.page),
        (Id::Nav(Page::Position), Page::Position)
    );
    let scene = w.scene();
    assert!(scene.widget(Id::Format).is_none(), "another page");
    w.key(Key::Up);
    assert_eq!(w.view.page, Page::Clock);

    let scene = w.scene();
    w.view.set_focus(&scene, Id::Insert(0));
    w.key(Key::Right);
    w.key(Key::End);
    assert_eq!(w.view.focus, Id::More);
    w.key(Key::Tab);
    assert_eq!(w.view.focus, Id::Font, "the parts are one stop");
    w.key_with(Key::Tab, SHIFT);
    assert_eq!(w.view.focus, Id::More, "which Tab comes back to");

    let scene = w.scene();
    w.view
        .set_focus(&scene, Id::Align(clock_core::TextAlignment::Center));
    w.key(Key::Right);
    assert_eq!(w.data().alignment, clock_core::TextAlignment::Right);

    let scene = w.scene();
    w.view.set_focus(&scene, Id::StartFrom);
    assert_eq!(w.data().start, "Time + ISO week date");
    assert_eq!(w.key(Key::Down), [Effect::Reload]);
    assert_eq!(w.data().start, "Work");
    assert_eq!(
        (w.data().format.as_str(), w.data().size.as_str()),
        ("%A %d", "12")
    );
}

#[test]
fn ctrl_tab_and_access_keys_work_from_anywhere() {
    let mut w = Window::new();
    w.key_with(Key::Tab, CTRL);
    assert_eq!(w.view.page, Page::Position);
    w.key_with(Key::PageUp, CTRL);
    assert_eq!(w.view.page, Page::Clock);
    w.key_with(Key::Char('F'), ALT);
    assert_eq!(w.view.focus, Id::Format);
    w.key_with(Key::Char('B'), ALT);
    assert!(w.data().bold);
    w.key_with(Key::Char('G'), ALT);
    assert!(matches!(w.view.focus, Id::Align(_)));
    w.key_with(Key::Char('X'), ALT);
    assert!(w.host.exited);
}

#[test]
fn every_access_key_is_a_letter_of_its_text_and_is_used_once() {
    let mut w = Window::new();
    let scene = w.scene();
    let mut used = Vec::new();
    for widget in &scene.widgets {
        if let Some((key, _)) = widget.access {
            let key = key.to_ascii_uppercase();
            assert!(!used.contains(&key), "{key} twice");
            used.push(key);
            // The size field's is shown nowhere: its label is the font's.
            if widget.id != Id::Size {
                assert!(widget.text.to_uppercase().contains(key), "{}", widget.text);
            }
        }
    }
    assert!(used.len() >= 12);
}

#[test]
fn enter_escape_and_editing_keys() {
    let mut w = Window::new();
    let scene = w.scene();
    w.view.set_focus(&scene, Id::Format);
    let (acts, used) = w.view.key(&scene, Key::Enter, Modifiers::default(), 0);
    assert!(
        acts.is_empty() && !used,
        "Enter is a new line in the editor"
    );
    let (_, used) = w.view.key(&scene, Key::Down, Modifiers::default(), 0);
    assert!(!used, "the editor keeps its arrows");
    assert_eq!(w.key(Key::Escape), [Effect::Close]);

    let scene = w.scene();
    w.view.set_focus(&scene, Id::Bold);
    assert_eq!(w.key(Key::Enter), [Effect::Close], "Enter elsewhere is OK");

    let scene = w.scene();
    w.view.set_focus(&scene, Id::Size);
    w.key(Key::Up);
    assert_eq!(w.data().size, "10");
    w.click(Id::SizeDown);
    assert_eq!((w.data().size.as_str(), w.view.focus), ("9", Id::Size));
}

#[test]
fn an_open_list_takes_the_keys_until_it_closes() {
    let mut w = Window::new();
    let scene = w.scene();
    w.view.set_focus(&scene, Id::Font);
    w.key(Key::Space);
    let popup = w.view.popup.clone().expect("open");
    assert_eq!(
        (popup.items[0].as_str(), popup.selected),
        ("System font", Some(0))
    );
    w.key(Key::Char('C'));
    assert_eq!(w.view.popup.as_ref().unwrap().active, 3, "Calibri");
    w.key(Key::Char('C'));
    assert_eq!(w.view.popup.as_ref().unwrap().active, 4, "the next C");
    w.key(Key::Enter);
    assert!(w.view.popup.is_none());
    assert_eq!(w.data().font, "Cambria");
    w.key(Key::Space);
    w.key(Key::Down);
    w.key(Key::Escape);
    assert!(
        w.view.popup.is_none(),
        "Escape closes the list, not the window"
    );
    assert_eq!(w.data().font, "Cambria");
    w.key_with(Key::Down, ALT);
    assert!(w.view.popup.is_some());
}

#[test]
fn inserting_applying_and_turning_colors_on_and_off() {
    let mut w = Window::new();
    assert_eq!(w.click(Id::Insert(1)), [Effect::Insert("%M".into())]);
    w.click(Id::More);
    let acts = w.view.popup_select(4);
    assert_eq!(w.perform(acts), [Effect::Insert("%S".into())]);

    assert_eq!(
        w.click(Id::TextColorSwitch),
        [Effect::PickColor(Id::TextColor, None)]
    );
    assert!(w.data().text_color.is_none(), "cancelled");
    w.session
        .set_color(&mut w.host, Id::TextColor, FontColor::new(200, 0, 0));
    assert_eq!(w.data().text_color, Some(Rgb::new(200, 0, 0)));
    assert!(w.data().can_apply);
    assert_eq!(w.click(Id::Apply), [Effect::Reload]);
    assert_eq!(w.data().status, "Settings applied.");
    assert_eq!(w.host.applied.len(), 1);
    assert!(!w.data().can_apply);
    assert_eq!(w.click(Id::TextColorSwitch), []);
    assert_eq!(w.data().status, "", "an edit clears the status");
    assert_eq!(w.click(Id::Cancel), [Effect::Close]);
    assert_eq!(w.host.applied.len(), 1);
    assert!(w.data().text_color.is_some(), "back to what is live");

    assert_eq!(w.click(Id::Reset), [Effect::Reload]);
    assert!(w.data().text_color.is_none());
    assert_eq!(w.click(Id::Ok), [Effect::Close]);
    assert_eq!(w.host.applied.len(), 2);
}

#[test]
fn an_invalid_format_keeps_the_last_clock_stale_and_apply_points_at_it() {
    let mut w = Window::new();
    assert_eq!(w.data().preview.lines, ["16:42", "2652.7"]);
    w.session.set_format(&mut w.host, "%H:%Q");
    let data = w.data();
    assert!(data.preview.stale);
    assert_eq!(data.preview.lines, ["16:42", "2652.7"]);
    assert!(data.format_message.contains("not a supported token"));
    assert!(w.scene().widget(Id::FormatMessage).is_some());
    let effects = w.click(Id::Apply);
    assert_eq!(effects, [Effect::Focus(Id::Format, Some(3..5))]);
    assert!(w.host.applied.is_empty());
    w.session.set_format(&mut w.host, "%H");
    assert!(!w.data().preview.stale);
}

#[test]
fn nothing_is_measured_without_a_change() {
    let mut w = Window::new();
    let checks = w.host.checks;
    for _ in 0..3 {
        let _ = w.data();
        w.key(Key::Tab);
    }
    w.session.set_format(&mut w.host, "%H:%M\n%g%V.%u");
    assert_eq!(w.host.checks, checks, "the same text is no change");
    w.session.set_format(&mut w.host, "%H:%M");
    assert_eq!(w.host.checks, checks + 1);
}

#[test]
fn an_unchanged_window_draws_the_same_commands() {
    let mut w = Window::new();
    let chrome = Chrome::new(Appearance::Normal {
        dark: false,
        accent: None,
    });
    let measure = Approximate { dpi: 96 };
    let data = w.data();
    let scene = w.scene();
    let first = paint(&scene, &w.view, chrome, &data.preview, &measure);
    w.view.pointer_move(&scene, 1, 1);
    assert_eq!(
        paint(&scene, &w.view, chrome, &data.preview, &measure),
        first
    );
    let ok = scene.widget(Id::Ok).unwrap().rect;
    w.view.pointer_move(&scene, ok.left + 1, ok.top + 1);
    assert_ne!(
        paint(&scene, &w.view, chrome, &data.preview, &measure),
        first
    );
}

/// Every state the page can be in: with all messages, and saved data blocking.
fn crowded(data: &mut PageData) {
    data.format_message = "This does not fit the clock space on the primary taskbar (needs \
        140 \u{d7} 40 px, 96 \u{d7} 48 px available) even at 6 pt. Use a shorter format or fewer \
        lines."
        .into();
    data.font_message = "Font family not found on this PC.".into();
    data.color_warning = "The text color is hard to read on the background color.".into();
    data.status = "Settings were not saved. The settings file could not be written. Your previous \
        settings are preserved."
        .into();
}

fn overlaps(a: ClientRect, b: ClientRect) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

#[test]
fn nothing_overlaps_or_is_cut_off_at_any_size_and_scaling() {
    let mut w = Window::new();
    let mut plain = w.data();
    let mut full = plain.clone();
    crowded(&mut full);
    plain.font = "An Unusually Long Font Family Name Semibold Condensed".into();
    for data in [&plain, &full] {
        for dpi in [96, 120, 144, 192] {
            for size in [MINIMUM_SIZE, (640, 480), PREFERRED_SIZE, (1200, 900)] {
                let scene = scene_of(data, size, dpi, 0);
                let measure = Approximate { dpi };
                let (width, height) = px(size, dpi);
                let what = format!("{size:?} at {dpi}");
                let controls: Vec<_> = scene.widgets.iter().filter(|w| w.focusable()).collect();
                for (at, a) in controls.iter().enumerate() {
                    let r = a.rect;
                    assert!(r.left >= 0 && r.right <= width, "{what}: {:?} {r:?}", a.id);
                    if !a.scrolls {
                        assert!(r.top >= 0 && r.bottom <= height, "{what}: {:?} {r:?}", a.id);
                    }
                    for b in &controls[at + 1..] {
                        if a.scrolls == b.scrolls {
                            assert!(!overlaps(r, b.rect), "{what}: {:?} on {:?}", a.id, b.id);
                        }
                    }
                }
                // Buttons hold their captions.
                for widget in &controls {
                    if matches!(widget.kind, Kind::Button | Kind::Primary | Kind::Chip) {
                        assert!(
                            measure.width(&widget.text, Font::Body) <= widget.rect.width()
                                || widget.kind == Kind::Chip,
                            "{what}: {}",
                            widget.text
                        );
                    }
                }
                // Text stays inside its card, and cards inside the window.
                let cards: Vec<_> = scene
                    .widgets
                    .iter()
                    .filter(|w| w.kind == Kind::Card)
                    .collect();
                for card in &cards {
                    assert!(card.rect.right <= width, "{what}");
                }
                for widget in scene.widgets.iter().filter(|w| {
                    matches!(w.kind, Kind::Text { .. } | Kind::Message { .. }) && w.scrolls
                }) {
                    assert!(
                        cards.iter().any(|c| c.rect.left <= widget.rect.left
                            && c.rect.right >= widget.rect.right
                            && c.rect.top <= widget.rect.top
                            && c.rect.bottom >= widget.rect.bottom),
                        "{what}: {} leaves its card",
                        widget.text
                    );
                }
                // The footer holds its status.
                if let Some(status) = scene.widget(Id::Status) {
                    assert!(
                        status.rect.bottom <= height && status.rect.top >= scene.viewport.bottom,
                        "{what}"
                    );
                    for id in [Id::Reset, Id::Ok] {
                        assert!(
                            !overlaps(status.rect, scene.widget(id).unwrap().rect),
                            "{what}"
                        );
                    }
                }
                assert!(scene.viewport.height() > scale_dip(80, dpi), "{what}");
            }
        }
    }
}

#[test]
fn every_control_can_be_scrolled_into_view_and_has_a_name() {
    let mut w = Window::new();
    w.size = MINIMUM_SIZE;
    let ids: Vec<Id> = w
        .scene()
        .widgets
        .iter()
        .filter(|w| w.focusable())
        .map(|w| w.id)
        .collect();
    for id in ids {
        let scene = w.scene();
        w.view.set_focus(&scene, id);
        let scene = w.scene();
        let widget = scene.widget(id).unwrap();
        assert_eq!(scene.visible(widget), Some(widget.rect), "{id:?}");
        assert!(!widget.name().is_empty(), "{id:?} has no name");
    }
}

/// The clock is a window of its own and would cover the lines around it.
#[test]
fn the_clock_leaves_the_lines_of_the_preview_alone() {
    for dpi in [96, 120, 144, 168, 192, 240] {
        let mut w = Window::new();
        w.dpi = dpi;
        let scene = w.scene();
        let line = scale_dip(1, dpi);
        let preview = scene.widget(Id::Preview).unwrap().rect;
        let taskbar = preview.bottom - super::scene::taskbar_height(dpi);
        assert!(scene.clock.top >= taskbar + line, "{dpi}");
        assert!(scene.clock.bottom <= preview.bottom - line, "{dpi}");
        assert_eq!(scene.clock.height(), scale_dip(48, dpi), "{dpi}");
    }
}

/// A touchpad sends a notch in small parts, which move as far as the notch does.
#[test]
fn small_turns_of_the_wheel_add_up_to_a_notch() {
    let mut w = Window::new();
    w.size = MINIMUM_SIZE;
    let turn = |w: &mut Window, delta| {
        let scene = w.scene();
        w.view.wheel(&scene, delta);
        w.view.scroll
    };
    assert_eq!(turn(&mut w, -120), 60);
    assert_eq!(turn(&mut w, 120), 0);
    assert_eq!([-1, -1, -1, -57].map(|d| turn(&mut w, d)), [0, 1, 1, 30]);
    w.click(Id::More);
    assert_eq!(w.view.popup.as_ref().map(|p| p.first), Some(0));
    turn(&mut w, -39);
    assert_eq!(w.view.popup.as_ref().map(|p| p.first), Some(0));
    turn(&mut w, -81);
    assert_eq!(w.view.popup.as_ref().map(|p| p.first), Some(3));
}

#[test]
fn a_list_opens_below_or_where_there_is_room() {
    let area = ClientRect::new(0, 0, 1024, 720);
    let metrics = (200, 30, 4);
    let low = ClientRect::new(900, 660, 100, 32);
    let (rect, rows) = place_list(low, area, metrics, 40);
    assert_eq!((rect.bottom, rows), (660, 12));
    assert!(rect.right <= area.right);
    let (rect, rows) = place_list(ClientRect::new(10, 10, 300, 32), area, metrics, 3);
    assert_eq!(
        (rect.top, rect.width(), rect.height(), rows),
        (42, 300, 98, 3)
    );
}

// Pictures: the display list as SVG, to look at on a machine without Windows.

fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
}
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn svg(cmds: &[Cmd], (width, height): (i32, i32), dpi: u32, out: &mut String) {
    let measure = Approximate { dpi };
    let mut clips = 0;
    for cmd in cmds {
        match cmd {
            Cmd::Rect {
                rect: r,
                radius,
                fill,
                stroke,
            } => {
                let (color, wide) = stroke.map_or(("none".into(), 0), |(c, w)| (hex(c), w));
                let half = f64::from(wide) / 2.0;
                let _ = write!(
                    out,
                    r#"<rect x="{}" y="{}" width="{}" height="{}" rx="{radius}" fill="{}" stroke="{color}" stroke-width="{wide}"/>"#,
                    f64::from(r.left) + half,
                    f64::from(r.top) + half,
                    f64::from(r.width()) - half * 2.0,
                    f64::from(r.height()) - half * 2.0,
                    fill.map_or("none".into(), hex),
                );
            }
            Cmd::Line {
                from,
                to,
                width,
                color,
            } => {
                let _ = write!(
                    out,
                    r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{}" stroke-width="{width}" stroke-linecap="round"/>"#,
                    from.0,
                    from.1,
                    to.0,
                    to.1,
                    hex(*color)
                );
            }
            Cmd::Text {
                rect,
                text,
                font,
                color,
                align,
                wrap,
            } => {
                let lines = if *wrap {
                    measure.wrap(text, *font, rect.width())
                } else {
                    text.split('\n').map(str::to_owned).collect()
                };
                text_lines(out, &measure, *rect, &lines, *font, *color, *align);
            }
            Cmd::EditText {
                rect,
                text,
                font,
                color,
            } => {
                let lines: Vec<_> = text.split('\n').map(str::to_owned).collect();
                text_lines(out, &measure, *rect, &lines, *font, *color, Align::Left);
            }
            Cmd::Clip(r) => {
                clips += 1;
                let id = format!("c{}", out.len());
                let _ = write!(
                    out,
                    r#"<clipPath id="{id}"><rect x="{}" y="{}" width="{}" height="{}"/></clipPath><g clip-path="url(#{id})">"#,
                    r.left,
                    r.top,
                    r.width(),
                    r.height()
                );
            }
            Cmd::Unclip => {
                clips -= 1;
                out.push_str("</g>");
            }
        }
    }
    assert_eq!(clips, 0);
    let _ = (width, height);
}

fn text_lines(
    out: &mut String,
    measure: &Approximate,
    rect: ClientRect,
    lines: &[String],
    font: Font,
    color: Rgb,
    align: Align,
) {
    let line = measure.line(font);
    let size = measure.size(font);
    let top = rect.top + (rect.height() - line * lines.len() as i32) / 2;
    for (at, text) in lines.iter().enumerate() {
        if text.is_empty() {
            continue;
        }
        let wide = measure.width(text, font);
        let x = match align {
            Align::Left => rect.left,
            Align::Center => rect.left + (rect.width() - wide) / 2,
        };
        let y = top + line * at as i32 + line * 3 / 4;
        let family = if font == Font::Mono {
            "Consolas, 'DejaVu Sans Mono', monospace"
        } else {
            "'Segoe UI Variable Text', 'Segoe UI', 'Open Sans', 'Noto Sans', sans-serif"
        };
        let weight = if font.bold() { 600 } else { 400 };
        let _ = write!(
            out,
            r#"<text x="{x}" y="{y}" font-family="{family}" font-size="{size}" font-weight="{weight}" fill="{}" textLength="{wide}" lengthAdjust="spacingAndGlyphs" xml:space="preserve">{}</text>"#,
            hex(color),
            escape(text)
        );
    }
}

/// The preview's clock, which the window draws with the clock's own code.
fn clock_svg(out: &mut String, scene: &Scene, data: &PageData, dpi: u32) {
    let r = scene.clock;
    let p = &data.preview;
    let color = if p.stale {
        session::dimmed(p.text, p.taskbar)
    } else {
        p.text
    };
    let line = scale_dip(16, dpi);
    let top = r.top + (r.height() - line * p.lines.len() as i32) / 2;
    for (at, text) in p.lines.iter().enumerate() {
        let _ = write!(
            out,
            r#"<text x="{}" y="{}" text-anchor="middle" font-family="'Segoe UI', 'Noto Sans', sans-serif" font-size="{}" fill="{}">{}</text>"#,
            (r.left + r.right) / 2,
            top + line * at as i32 + line * 3 / 4,
            scale_dip(12, dpi),
            hex(color),
            escape(text)
        );
    }
}

fn picture(w: &mut Window, chrome: Chrome) -> String {
    let data = w.data();
    let scene = w.scene();
    let measure = Approximate { dpi: w.dpi };
    let (width, height) = scene.size;
    let mut body = String::new();
    svg(
        &paint(&scene, &w.view, chrome, &data.preview, &measure),
        scene.size,
        w.dpi,
        &mut body,
    );
    if scene
        .widget(Id::Preview)
        .is_some_and(|p| scene.visible(p).is_some())
    {
        clock_svg(&mut body, &scene, &data, w.dpi);
    }
    if let Some(popup) = &w.view.popup {
        let owner = scene.widget(popup.owner).unwrap().rect;
        let (row, border) = list_metrics(w.dpi);
        let (rect, _) = place_list(
            owner,
            ClientRect::new(0, 0, width, height),
            (scale_dip(230, w.dpi), row, border),
            popup.items.len(),
        );
        let _ = write!(
            body,
            r#"<g transform="translate({} {})">"#,
            rect.left, rect.top
        );
        svg(
            &paint_popup(popup, (rect.width(), rect.height()), chrome, w.dpi),
            (rect.width(), rect.height()),
            w.dpi,
            &mut body,
        );
        body.push_str("</g>");
    }
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}">{body}</svg>"#
    )
}

/// `SETTINGS_WINDOW_SHOTS=folder cargo test -p clock-windows --lib pictures -- --ignored`
#[test]
#[ignore = "writes pictures for a person to look at"]
fn pictures() {
    let folder = std::path::PathBuf::from(
        std::env::var_os("SETTINGS_WINDOW_SHOTS").expect("SETTINGS_WINDOW_SHOTS"),
    );
    std::fs::create_dir_all(&folder).unwrap();
    let appearances = [
        (
            "light",
            Appearance::Normal {
                dark: false,
                accent: None,
            },
            SystemAppearance::Light,
        ),
        (
            "dark",
            Appearance::Normal {
                dark: true,
                accent: None,
            },
            SystemAppearance::Dark,
        ),
        (
            "high-contrast",
            Appearance::HighContrast(SystemColors {
                window: Rgb::new(0, 0, 0),
                window_text: Rgb::new(255, 255, 255),
                button: Rgb::new(0, 0, 0),
                button_text: Rgb::new(255, 255, 255),
                highlight: Rgb::new(26, 235, 255),
                highlight_text: Rgb::new(0, 0, 0),
                gray_text: Rgb::new(63, 242, 63),
            }),
            SystemAppearance::HighContrast {
                background: Rgb::new(0, 0, 0),
                foreground: Rgb::new(255, 255, 255),
            },
        ),
    ];
    let save = |name: String, svg: String| {
        std::fs::write(folder.join(format!("{name}.svg")), svg).unwrap();
    };
    for (theme, appearance, system) in appearances {
        let chrome = Chrome::new(appearance);
        for (percent, dpi) in [(100, 96), (200, 192)] {
            let mut w = Window::new();
            w.dpi = dpi;
            w.host.system = system;
            save(format!("clock-{theme}-{percent}"), picture(&mut w, chrome));
            // The whole page at once.
            w.size = (PREFERRED_SIZE.0, 1040);
            save(
                format!("clock-{theme}-{percent}-tall"),
                picture(&mut w, chrome),
            );
        }
        let mut w = Window::new();
        w.host.system = system;
        w.size = (PREFERRED_SIZE.0, 1100);
        w.session.set_format(&mut w.host, "%H:%M %Q\n%g%V.%u");
        w.session
            .set_color(&mut w.host, Id::TextColor, FontColor::new(110, 110, 110));
        w.session
            .set_color(&mut w.host, Id::Background, FontColor::new(140, 140, 140));
        w.key_with(Key::Char('F'), ALT);
        save(format!("clock-{theme}-invalid"), picture(&mut w, chrome));
        let mut w = Window::new();
        w.host.system = system;
        w.key_with(Key::Char('Y'), ALT);
        w.key(Key::Space);
        save(format!("clock-{theme}-list"), picture(&mut w, chrome));
        let mut w = Window::new();
        w.host.system = system;
        w.key(Key::Tab);
        w.key(Key::Tab);
        w.key(Key::Tab);
        save(format!("clock-{theme}-focus"), picture(&mut w, chrome));
        let mut w = Window::new();
        w.host.system = system;
        w.size = MINIMUM_SIZE;
        w.session.set_font_size(&mut w.host, "99");
        w.click(Id::Apply);
        w.view.scroll = 0;
        save(format!("clock-{theme}-small"), picture(&mut w, chrome));
    }
}
