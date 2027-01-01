//! Colors for drawn windows, including system high contrast.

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

/// WCAG contrast ratio, 1.0 (identical) to 21.0 (black on white).
pub fn contrast_ratio(a: Rgb, b: Rgb) -> f64 {
    let (la, lb) = (a.luminance(), b.luminance());
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// What Windows says, before any color is chosen.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Appearance {
    /// `accent` is the shade Windows uses on that mode's surfaces; `None` when
    /// it cannot be read.
    Normal {
        dark: bool,
        accent: Option<Rgb>,
    },
    HighContrast(SystemColors),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SystemColors {
    pub window: Rgb,
    pub window_text: Rgb,
    pub button: Rgb,
    pub button_text: Rgb,
    pub highlight: Rgb,
    pub highlight_text: Rgb,
    pub gray_text: Rgb,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Chrome {
    pub dark: bool,
    pub high_contrast: bool,
    pub window: Rgb,
    pub card: Rgb,
    /// Card edges and dividers.
    pub line: Rgb,
    pub text: Rgb,
    pub dim: Rgb,
    pub disabled: Rgb,
    pub control: Rgb,
    pub control_edge: Rgb,
    /// The stronger lower edge of fields, and the outline of an off switch.
    pub control_under: Rgb,
    pub hover: Rgb,
    pub selected: Rgb,
    pub selected_text: Rgb,
    pub accent: Rgb,
    pub on_accent: Rgb,
    pub focus: Rgb,
    pub error: Rgb,
}

const fn rgb(value: u32) -> Rgb {
    Rgb::new((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

/// Text on the accent has to read; Windows accents of any lightness exist.
fn on(accent: Rgb) -> Rgb {
    let (black, white) = (rgb(0), rgb(0xffffff));
    if contrast_ratio(accent, white) >= 4.5 {
        white
    } else if contrast_ratio(accent, black) > contrast_ratio(accent, white) {
        black
    } else {
        white
    }
}

impl Chrome {
    pub fn new(appearance: Appearance) -> Self {
        match appearance {
            Appearance::HighContrast(c) => Self {
                dark: contrast_ratio(c.window, rgb(0)) < contrast_ratio(c.window, rgb(0xffffff)),
                high_contrast: true,
                window: c.window,
                card: c.window,
                line: c.window_text,
                text: c.window_text,
                dim: c.window_text,
                disabled: c.gray_text,
                control: c.button,
                control_edge: c.button_text,
                control_under: c.button_text,
                hover: c.window,
                selected: c.highlight,
                selected_text: c.highlight_text,
                accent: c.highlight,
                on_accent: c.highlight_text,
                focus: c.window_text,
                error: c.window_text,
            },
            Appearance::Normal { dark, accent } => {
                let accent = accent.unwrap_or(rgb(if dark { 0x60cdff } else { 0x005fb8 }));
                let pick = |light: u32, night: u32| rgb(if dark { night } else { light });
                let text = pick(0x1b1b1b, 0xffffff);
                let hover = pick(0xe8e8e8, 0x333333);
                Self {
                    dark,
                    high_contrast: false,
                    window: pick(0xf3f3f3, 0x202020),
                    card: pick(0xfdfdfd, 0x2b2b2b),
                    line: pick(0xe3e3e3, 0x383838),
                    text,
                    dim: pick(0x5f5f5f, 0xb8b8b8),
                    disabled: pick(0x9d9d9d, 0x777777),
                    control: pick(0xffffff, 0x353535),
                    control_edge: pick(0xd0d0d0, 0x484848),
                    control_under: pick(0x8a8a8a, 0x9a9a9a),
                    hover,
                    selected: hover,
                    selected_text: text,
                    accent,
                    on_accent: on(accent),
                    focus: text,
                    error: pick(0xc42b1c, 0xff99a4),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_text_color_reads_on_its_background_with_any_accent() {
        for dark in [false, true] {
            for accent in [
                None,
                Some(rgb(0xffff00)),
                Some(rgb(0x101060)),
                Some(rgb(0x777777)),
            ] {
                let c = Chrome::new(Appearance::Normal { dark, accent });
                for (text, background) in [
                    (c.text, c.window),
                    (c.text, c.card),
                    (c.dim, c.window),
                    (c.dim, c.card),
                    (c.error, c.card),
                    (c.selected_text, c.selected),
                ] {
                    assert!(contrast_ratio(text, background) >= 4.5, "{dark} {text:?}");
                }
                assert!(contrast_ratio(c.on_accent, c.accent) >= 4.4, "{accent:?}");
            }
        }
    }

    #[test]
    fn high_contrast_uses_only_the_system_colors() {
        let system = SystemColors {
            window: rgb(0),
            window_text: rgb(0xffffff),
            button: rgb(0x000001),
            button_text: rgb(0xffff00),
            highlight: rgb(0x1aebff),
            highlight_text: rgb(0x000002),
            gray_text: rgb(0x3ff23f),
        };
        let c = Chrome::new(Appearance::HighContrast(system));
        assert!(c.dark && c.high_contrast);
        assert_eq!(
            (c.accent, c.on_accent, c.disabled, c.control_edge),
            (
                system.highlight,
                system.highlight_text,
                system.gray_text,
                system.button_text
            )
        );
    }
}
