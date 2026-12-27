//! The colors of the clock: those of its taskbar, or those of the platform
//! appearance while the taskbar's are not known.
//!
//! The rules are portable and unit tested. Only the system query at the bottom
//! touches Win32. The taskbar's color is read from the screen (see
//! [`crate::matching`]); without it, and under high contrast, the opaque colors
//! come from per-user shell settings or high-contrast system colors. The accent
//! is an approximation, not the taskbar's wallpaper/transparency composition.
use clock_core::FontColor;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}
impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
    /// WCAG relative luminance in 0.0..=1.0.
    fn luminance(self) -> f64 {
        let channel = |value: u8| {
            let c = f64::from(value) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(self.r) + 0.7152 * channel(self.g) + 0.0722 * channel(self.b)
    }
}
impl From<FontColor> for Rgb {
    fn from(color: FontColor) -> Self {
        Self::new(color.r, color.g, color.b)
    }
}
/// WCAG contrast ratio, 1.0 (identical) to 21.0 (black on white).
pub fn contrast_ratio(a: Rgb, b: Rgb) -> f64 {
    let (la, lb) = (a.luminance(), b.luminance());
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Why a palette was chosen. High contrast always wins over the cosmetic setting.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum PaletteKind {
    Light,
    Dark,
    Accent,
    HighContrast,
}
/// Fully opaque colors; there is no alpha channel by design.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Palette {
    pub kind: PaletteKind,
    pub background: Rgb,
    pub foreground: Rgb,
}
impl Palette {
    pub const LIGHT: Self = Self {
        kind: PaletteKind::Light,
        background: Rgb::new(243, 243, 243),
        foreground: Rgb::new(0, 0, 0),
    };
    pub const DARK: Self = Self {
        kind: PaletteKind::Dark,
        background: Rgb::new(32, 32, 32),
        foreground: Rgb::new(255, 255, 255),
    };
    /// Development harnesses that verify coverage by pixel color use fixed colors.
    pub const fn fixed(background: Rgb, foreground: Rgb) -> Self {
        Self {
            kind: PaletteKind::Dark,
            background,
            foreground,
        }
    }
}

/// The platform's resolved appearance, independent of the user's preference.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SystemAppearance {
    Light,
    Dark,
    Accent { background: Rgb },
    HighContrast { background: Rgb, foreground: Rgb },
}

/// The accent selection and the taskbar opt-in are separate Windows settings.
/// Windows light mode does not display a taskbar accent. Unreadable/missing
/// accent data falls back to the ordinary system palette.
#[cfg(any(windows, test))]
fn taskbar_appearance(light: bool, accent_enabled: bool, accent: Option<Rgb>) -> SystemAppearance {
    if light {
        SystemAppearance::Light
    } else if accent_enabled && let Some(background) = accent {
        SystemAppearance::Accent { background }
    } else {
        SystemAppearance::Dark
    }
}

const BLACK: Rgb = Rgb::new(0, 0, 0);
const WHITE: Rgb = Rgb::new(255, 255, 255);
/// The text of the Windows mode is kept down to this contrast.
const READABLE: f64 = 4.5;
/// Once the other text is in use, the mode's own returns only from this contrast,
/// so that a color near the limit does not make the text flip back and forth.
const READABLE_AGAIN: f64 = 5.0;

/// Black or white, whichever contrasts with `background` more.
fn readable(background: Rgb) -> Rgb {
    if contrast_ratio(background, BLACK) > contrast_ratio(background, WHITE) {
        BLACK
    } else {
        WHITE
    }
}

fn high_contrast_palette(system: SystemAppearance) -> Option<Palette> {
    match system {
        SystemAppearance::HighContrast {
            background,
            foreground,
        } => Some(Palette {
            kind: PaletteKind::HighContrast,
            background,
            foreground,
        }),
        _ => None,
    }
}

/// The colors of the platform appearance alone: what a clock shows while its
/// taskbar's color is not known, and under high contrast.
pub fn fallback(system: SystemAppearance) -> Palette {
    match system {
        SystemAppearance::Light => Palette::LIGHT,
        SystemAppearance::Dark => Palette::DARK,
        SystemAppearance::Accent { background } => Palette {
            kind: PaletteKind::Accent,
            background,
            foreground: readable(background),
        },
        SystemAppearance::HighContrast {
            background,
            foreground,
        } => Palette {
            kind: PaletteKind::HighContrast,
            background,
            foreground,
        },
    }
}

/// The text on a taskbar of color `background`: black in the light Windows mode
/// and white in the dark one, like the taskbar's icons, and the other one only
/// when that is hard to read. `previous` is the text now in use.
pub fn text_color(system: SystemAppearance, background: Rgb, previous: Option<Rgb>) -> Rgb {
    let (usual, other) = if system == SystemAppearance::Light {
        (BLACK, WHITE)
    } else {
        (WHITE, BLACK)
    };
    let needed = if previous == Some(other) {
        READABLE_AGAIN
    } else {
        READABLE
    };
    if contrast_ratio(background, usual) < needed {
        other
    } else {
        usual
    }
}

/// What was read from one taskbar, and the text that goes with it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TaskbarColors {
    pub background: Rgb,
    /// The taskbar's 1px line along the clock's top.
    pub edge: Rgb,
    pub text: Rgb,
}

fn painted(background: Rgb, foreground: Rgb) -> Palette {
    Palette {
        kind: if foreground == BLACK {
            PaletteKind::Light
        } else {
            PaletteKind::Dark
        },
        background,
        foreground,
    }
}

/// The colors of one taskbar and, when they were read from it, its 1px edge
/// line. High contrast always wins.
pub fn taskbar_palette(
    system: SystemAppearance,
    taskbar: Option<TaskbarColors>,
) -> (Palette, Option<Rgb>) {
    match taskbar {
        Some(colors) if high_contrast_palette(system).is_none() => {
            (painted(colors.background, colors.text), Some(colors.edge))
        }
        _ => (fallback(system), None),
    }
}

/// [`taskbar_palette`] for a clock window. A custom background takes the place of
/// the taskbar's color, with black or white text, whichever reads better on it.
/// It has no taskbar edge line. The cover over the Windows clock is not a clock
/// window and keeps [`taskbar_palette`].
pub fn clock_palette(
    system: SystemAppearance,
    taskbar: Option<TaskbarColors>,
    background: Option<Rgb>,
) -> (Palette, Option<Rgb>) {
    match (background, high_contrast_palette(system)) {
        (_, Some(palette)) => (palette, None),
        (Some(color), None) => (painted(color, readable(color)), None),
        (None, None) => taskbar_palette(system, taskbar),
    }
}

/// Whether anything drawn on a taskbar uses its color. With a custom background
/// only the cover over the Windows clock still does.
pub fn needs_sample(system: SystemAppearance, background: Option<Rgb>, has_cover: bool) -> bool {
    !matches!(system, SystemAppearance::HighContrast { .. }) && (background.is_none() || has_cover)
}

/// Turns repeated platform notifications into the resolved appearance revision.
/// Only a distinct resolved appearance produces a new revision, so unrelated
/// `WM_SETTINGCHANGE` traffic does not repaint every overlay.
#[derive(Clone, Debug)]
pub struct AppearanceTracker {
    current: SystemAppearance,
    revision: u64,
}
impl AppearanceTracker {
    pub fn new(initial: SystemAppearance) -> Self {
        Self {
            current: initial,
            revision: 0,
        }
    }
    pub fn current(&self) -> SystemAppearance {
        self.current
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Returns the new revision for `Event::ThemeChanged` when the value changed.
    pub fn observe(&mut self, appearance: SystemAppearance) -> Option<u64> {
        if appearance == self.current {
            return None;
        }
        self.current = appearance;
        self.revision = self.revision.wrapping_add(1);
        Some(self.revision)
    }
}

#[cfg(windows)]
mod native {
    use super::{Rgb, SystemAppearance, taskbar_appearance};
    use crate::bindings::{
        COLOR_WINDOW, COLOR_WINDOWTEXT, GetSysColor, HCF_HIGHCONTRASTON, HIGHCONTRASTW,
        HKEY_CURRENT_USER, LPARAM, RRF_RT_REG_DWORD, RegGetValueW, SPI_GETHIGHCONTRAST,
        SystemParametersInfoW, WM_DWMCOLORIZATIONCOLORCHANGED, WM_SETTINGCHANGE, WM_SYSCOLORCHANGE,
        WM_THEMECHANGED,
    };
    use windows_core::{PCWSTR, w};

    fn colorref(value: u32) -> Rgb {
        Rgb::new(value as u8, (value >> 8) as u8, (value >> 16) as u8)
    }
    fn high_contrast() -> bool {
        let mut info = HIGHCONTRASTW {
            cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        // SAFETY: `info` is a correctly sized, writable HIGHCONTRASTW.
        unsafe {
            SystemParametersInfoW(
                SPI_GETHIGHCONTRAST as u32,
                info.cbSize,
                (&mut info as *mut HIGHCONTRASTW).cast(),
                0,
            )
        }
        .as_bool()
            && info.dwFlags & HCF_HIGHCONTRASTON as u32 != 0
    }
    fn read_dword(key: PCWSTR, value: PCWSTR) -> Option<u32> {
        let mut data = 0u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        // SAFETY: the buffer and size describe `data`; callers pass static strings.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key,
                value,
                RRF_RT_REG_DWORD as u32,
                None,
                Some((&mut data as *mut u32).cast()),
                Some(&mut size),
            )
        };
        (status == 0 && size == 4).then_some(data)
    }

    /// Cheap enough for notification handlers; never call from a paint loop.
    pub fn system_appearance() -> SystemAppearance {
        if high_contrast() {
            // SAFETY: GetSysColor accepts these documented indices.
            let (background, foreground) =
                unsafe { (GetSysColor(COLOR_WINDOW), GetSysColor(COLOR_WINDOWTEXT)) };
            SystemAppearance::HighContrast {
                background: colorref(background),
                foreground: colorref(foreground),
            }
        } else {
            let key = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
            let light = read_dword(key, w!("SystemUsesLightTheme")).unwrap_or(1) != 0;
            // This is the Start/taskbar toggle, NOT DWM\ColorPrevalence
            // (which applies to title bars and window borders).
            let enabled = read_dword(key, w!("ColorPrevalence")) == Some(1);
            // Explorer's resolved accent tracks manual and wallpaper-derived
            // selection alike. This registry value is a shell compatibility
            // detail, not a supported API for the final composited taskbar RGB.
            // Its DWORD stores ABGR; use the low RGB bytes, ignoring alpha.
            let accent = if !light && enabled {
                read_dword(
                    w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent"),
                    w!("AccentColorMenu"),
                )
                .map(colorref)
            } else {
                None
            };
            taskbar_appearance(light, enabled, accent)
        }
    }

    /// True for messages after which the appearance must be re-read. The caller
    /// feeds the result to `AppearanceTracker::observe`.
    pub fn is_appearance_message(message: u32, lparam: LPARAM) -> bool {
        match message as i32 {
            WM_SYSCOLORCHANGE | WM_THEMECHANGED | WM_DWMCOLORIZATIONCOLORCHANGED => true,
            WM_SETTINGCHANGE => {
                if lparam == 0 {
                    return true;
                }
                // SAFETY: for WM_SETTINGCHANGE a nonzero LPARAM is a NUL-terminated
                // string valid for the duration of the message.
                let text = unsafe { PCWSTR(lparam as *const u16).to_string() }.unwrap_or_default();
                text == "ImmersiveColorSet" || text == "WindowsThemeElement"
            }
            _ => false,
        }
    }
}
#[cfg(windows)]
pub use native::{is_appearance_message, system_appearance};

#[cfg(test)]
mod tests {
    use super::*;

    const TASKBAR: TaskbarColors = TaskbarColors {
        background: Rgb::new(10, 20, 30),
        edge: Rgb::new(40, 50, 60),
        text: WHITE,
    };

    #[test]
    fn a_custom_background_replaces_the_taskbar_color_and_picks_the_readable_text() {
        let accent = SystemAppearance::Accent {
            background: Rgb::new(24, 80, 130),
        };
        for system in [SystemAppearance::Light, SystemAppearance::Dark, accent] {
            for (background, text) in [
                (Rgb::new(250, 220, 60), BLACK),
                (Rgb::new(90, 0, 120), WHITE),
                (Rgb::new(128, 128, 128), BLACK),
            ] {
                let (palette, edge) = clock_palette(system, Some(TASKBAR), Some(background));
                assert_eq!(palette.background, background);
                assert_eq!(palette.foreground, text, "{background:?}");
                assert_eq!(edge, None, "no taskbar line over a custom color");
            }
        }
    }

    #[test]
    fn a_clock_matches_its_taskbar_and_falls_back_to_the_windows_colors() {
        for system in [SystemAppearance::Light, SystemAppearance::Dark] {
            let (palette, edge) = clock_palette(system, Some(TASKBAR), None);
            assert_eq!(palette.background, TASKBAR.background);
            assert_eq!(palette.foreground, TASKBAR.text);
            assert_eq!(edge, Some(TASKBAR.edge));
            assert_eq!(clock_palette(system, None, None), (fallback(system), None));
        }
    }

    #[test]
    fn high_contrast_wins_over_the_taskbar_and_a_custom_background() {
        for background in [None, Some(Rgb::new(250, 220, 60))] {
            let (palette, edge) = clock_palette(HC_BLACK, Some(TASKBAR), background);
            assert_eq!(palette.kind, PaletteKind::HighContrast);
            assert_eq!(palette.background, BLACK);
            assert_eq!(palette.foreground, WHITE);
            assert_eq!(edge, None);
        }
        assert_eq!(
            taskbar_palette(HC_BLACK, Some(TASKBAR)),
            (fallback(HC_BLACK), None)
        );
    }

    #[test]
    fn the_text_follows_the_windows_mode_until_it_is_hard_to_read() {
        let gray = |value| Rgb::new(value, value, value);
        let dark = SystemAppearance::Dark;
        let light = SystemAppearance::Light;
        // White on a mid gray that black would contrast with more, but which is
        // still readable: the mode wins.
        assert_eq!(text_color(dark, gray(118), None), WHITE);
        assert_eq!(text_color(dark, gray(119), None), BLACK);
        assert_eq!(text_color(light, gray(117), None), BLACK);
        assert_eq!(text_color(light, gray(116), None), WHITE);
        // Around the limit the text stays where it is.
        assert_eq!(text_color(dark, gray(115), Some(BLACK)), BLACK);
        assert_eq!(text_color(dark, gray(100), Some(BLACK)), WHITE);
        assert_eq!(text_color(light, gray(120), Some(WHITE)), WHITE);
        assert_eq!(text_color(light, gray(140), Some(WHITE)), BLACK);
        // An accent taskbar is the dark mode.
        let accent = SystemAppearance::Accent {
            background: gray(60),
        };
        assert_eq!(text_color(accent, gray(60), None), WHITE);
        // Either way the text in use is readable.
        for value in 0..=255 {
            for system in [light, dark] {
                let text = text_color(system, gray(value), None);
                assert!(contrast_ratio(gray(value), text) >= 4.5, "{value}");
            }
        }
    }

    #[test]
    fn a_taskbar_sample_is_taken_only_while_something_shows_it() {
        let color = Some(Rgb::new(1, 2, 3));
        let dark = SystemAppearance::Dark;
        assert!(needs_sample(dark, None, false));
        assert!(needs_sample(dark, None, true));
        assert!(needs_sample(dark, color, true), "the cover still blends in");
        assert!(!needs_sample(dark, color, false));
        assert!(!needs_sample(HC_BLACK, None, true));
    }

    const HC_BLACK: SystemAppearance = SystemAppearance::HighContrast {
        background: Rgb::new(0, 0, 0),
        foreground: Rgb::new(255, 255, 255),
    };

    #[test]
    fn taskbar_accent_requires_its_own_toggle_and_dark_system_mode() {
        let accent = Rgb::new(24, 80, 130);
        assert_eq!(
            taskbar_appearance(false, false, Some(accent)),
            SystemAppearance::Dark
        );
        assert_eq!(
            taskbar_appearance(true, true, Some(accent)),
            SystemAppearance::Light
        );
        assert_eq!(
            taskbar_appearance(false, true, None),
            SystemAppearance::Dark
        );
        assert_eq!(
            taskbar_appearance(false, true, Some(accent)),
            SystemAppearance::Accent { background: accent }
        );
    }
    #[test]
    fn accent_palettes_have_readable_text() {
        for background in [
            Rgb::new(0, 0, 0),
            Rgb::new(255, 255, 255),
            Rgb::new(24, 80, 130),
            Rgb::new(130, 100, 180),
        ] {
            let palette = fallback(SystemAppearance::Accent { background });
            assert_eq!(palette.background, background);
            assert_eq!(palette.kind, PaletteKind::Accent);
            assert!(contrast_ratio(background, palette.foreground) >= 4.5);
        }
    }
    #[test]
    fn automatic_accent_changes_advance_the_appearance_revision() {
        let first = SystemAppearance::Accent {
            background: Rgb::new(12, 34, 56),
        };
        let second = SystemAppearance::Accent {
            background: Rgb::new(78, 90, 12),
        };
        let mut tracker = AppearanceTracker::new(first);
        assert_eq!(tracker.observe(first), None);
        assert_eq!(tracker.observe(second), Some(1));
        assert_eq!(tracker.observe(second), None);
        assert_eq!(tracker.observe(SystemAppearance::Dark), Some(2));
    }

    #[test]
    fn built_in_palettes_are_readable() {
        assert!(contrast_ratio(Palette::LIGHT.background, Palette::LIGHT.foreground) >= 7.0);
        assert!(contrast_ratio(Palette::DARK.background, Palette::DARK.foreground) >= 7.0);
        assert!((contrast_ratio(Rgb::new(0, 0, 0), Rgb::new(255, 255, 255)) - 21.0).abs() < 1e-9);
        assert!((contrast_ratio(Rgb::new(9, 9, 9), Rgb::new(9, 9, 9)) - 1.0).abs() < 1e-9);
    }
    #[test]
    fn tracker_reports_only_distinct_appearance_changes() {
        let mut tracker = AppearanceTracker::new(SystemAppearance::Light);
        assert_eq!(tracker.observe(SystemAppearance::Light), None);
        assert_eq!(tracker.observe(SystemAppearance::Dark), Some(1));
        assert_eq!(tracker.observe(SystemAppearance::Dark), None);
        assert_eq!(tracker.observe(HC_BLACK), Some(2));
        // Different high-contrast colors are a different resolved appearance.
        let other = SystemAppearance::HighContrast {
            background: Rgb::new(255, 255, 255),
            foreground: Rgb::new(0, 0, 0),
        };
        assert_eq!(tracker.observe(other), Some(3));
        assert_eq!(tracker.current(), other);
        assert_eq!(tracker.revision(), 3);
    }
}
