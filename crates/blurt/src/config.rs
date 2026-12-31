//! The options of the command bar and notes.

use crate::complete::Sources;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Config {
    pub hotkey: String,
    /// In the file this and its hotkey are still called `jot`, as in older versions.
    #[serde(rename = "jot")]
    pub notes: bool,
    #[serde(rename = "jot_hotkey")]
    pub notes_hotkey: String,
    /// Where the notes are. Empty for the usual file.
    pub notes_file: String,
    pub font: String,
    pub font_size: i32,
    #[serde(with = "hex")]
    pub background: u32,
    #[serde(with = "hex")]
    pub text: u32,
    #[serde(with = "hex")]
    pub accent: u32,
    pub opacity: u8,
    pub idle_opacity: u8,
    pub idle: String,
    /// No background and stripe between commands.
    pub text_only: bool,
    /// Clicks pass through the bar while it is idle.
    pub ghost: bool,
    pub auto_hide: bool,
    pub stay_on_top: bool,
    pub locked: bool,
    pub chase_cursor: bool,
    /// Show the bar in Alt-Tab. Off by default, so Alt-Tab skips it.
    pub allow_alt_tab: bool,
    /// Take the chosen hotkey with a keyboard hook, even if Windows owns it.
    pub take_hotkey: bool,
    pub web_extensions: Vec<String>,
    pub suggest: Sources,
}

impl Default for Config {
    fn default() -> Self {
        let endings =
            ".com,.net,.org,.edu,.gov,.io,.co,.dev,.app,.ai,.ly,.ms,.de,.uk,.nl,.eu,.fr,.jp";
        Config {
            hotkey: "Win+Q".into(),
            notes: true,
            notes_hotkey: "Win+J".into(),
            notes_file: String::new(),
            font: "Segoe UI".into(),
            font_size: 13,
            background: 0x1D2A2E,
            text: 0xF3EEE3,
            accent: 0xFF7A59,
            opacity: 100,
            idle_opacity: 85,
            idle: "{time}   {date}   cpu {cpu}   mem {mem}".into(),
            text_only: false,
            ghost: false,
            auto_hide: false,
            stay_on_top: true,
            locked: false,
            chase_cursor: false,
            allow_alt_tab: false,
            take_hotkey: false,
            web_extensions: endings.split(',').map(str::to_owned).collect(),
            suggest: Sources::ALL,
        }
    }
}

impl Config {
    /// For a line that failed: a red that shows on the background.
    pub fn failed_color(&self) -> u32 {
        let [_, r, g, b] = self.background.to_be_bytes().map(u32::from);
        if 299 * r + 587 * g + 114 * b < 128_000 {
            0xFF6B6B
        } else {
            0xB00020
        }
    }

    /// Reads `blurt.ini`, which older versions had. Comments start with a semicolon.
    pub fn parse(text: &str) -> Self {
        let mut c = Self::default();
        for (k, v) in pairs(text) {
            c.set(&k.to_lowercase(), v)
        }
        c
    }

    /// Change one option. A value that makes no sense changes nothing.
    pub fn set(&mut self, key: &str, v: &str) {
        let on = || matches!(v.to_lowercase().as_str(), "1" | "yes" | "true" | "on");
        match key {
            "hotkey" => self.hotkey = v.into(),
            "jot" => self.notes = on(),
            "jot_hotkey" => self.notes_hotkey = v.into(),
            "notes_file" => self.notes_file = v.into(),
            "font" => self.font = v.into(),
            "font_size" => self.font_size = v.parse().unwrap_or(self.font_size),
            "background" => self.background = color(v).unwrap_or(self.background),
            "text" => self.text = color(v).unwrap_or(self.text),
            "accent" => self.accent = color(v).unwrap_or(self.accent),
            "opacity" => self.opacity = v.parse().unwrap_or(self.opacity),
            "idle_opacity" => self.idle_opacity = v.parse().unwrap_or(self.idle_opacity),
            "idle" => self.idle = v.into(),
            "text_only" => self.text_only = on(),
            "ghost" => self.ghost = on(),
            "auto_hide" => self.auto_hide = on(),
            "stay_on_top" => self.stay_on_top = on(),
            "locked" => self.locked = on(),
            "chase_cursor" => self.chase_cursor = on(),
            "allow_alt_tab" => self.allow_alt_tab = on(),
            "take_hotkey" => self.take_hotkey = on(),
            "suggest" => self.suggest = Sources::parse(v),
            "web_extensions" => self.web_extensions = v.split(',').map(str::to_owned).collect(),
            _ => {}
        }
        self.tidy();
    }

    /// Bring values that could make the bar unusable back in range.
    pub fn tidy(&mut self) {
        if self.font.trim().is_empty() {
            self.font = Self::default().font
        }
        self.font_size = self.font_size.clamp(6, 72);
        self.opacity = self.opacity.clamp(20, 100);
        self.idle_opacity = self.idle_opacity.clamp(20, 100);
        for e in &mut self.web_extensions {
            *e = e.trim().to_lowercase()
        }
        self.web_extensions
            .retain(|e| e.len() > 1 && e.starts_with('.'));
    }
}

fn color(v: &str) -> Option<u32> {
    v.strip_prefix('#')
        .filter(|h| h.len() == 6)
        .and_then(|h| u32::from_str_radix(h, 16).ok())
}
/// Colors are `#RRGGBB` in the file.
mod hex {
    use serde::{de::Error, Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(c: &u32, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(&format_args!("#{c:06X}"))
    }
    pub fn deserialize<'d, D: Deserializer<'d>>(d: D) -> Result<u32, D::Error> {
        let text = String::deserialize(d)?;
        super::color(&text).ok_or_else(|| D::Error::custom(format!("\"{text}\" is not a color")))
    }
}

/// The lines of an ini file.
pub fn pairs(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.lines()
        .filter(|l| !l.trim_start().starts_with(';'))
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim(), v.trim()))
}

pub const ALT: u32 = 1;
pub const CTRL: u32 = 2;
pub const SHIFT: u32 = 4;
pub const WIN: u32 = 8;

/// "Ctrl+Alt+K" to the modifier bits and virtual key that RegisterHotKey expects.
pub fn hotkey(s: &str) -> Option<(u32, u32)> {
    let (mut mods, mut key) = (0, None);
    for part in s.split('+').map(|p| p.trim().to_lowercase()) {
        let vk = match part.as_str() {
            "alt" => {
                mods |= ALT;
                continue;
            }
            "ctrl" | "control" => {
                mods |= CTRL;
                continue;
            }
            "shift" => {
                mods |= SHIFT;
                continue;
            }
            "win" => {
                mods |= WIN;
                continue;
            }
            "space" => 0x20,
            "insert" => 0x2D,
            "home" => 0x24,
            "end" => 0x23,
            "pause" => 0x13,
            "`" => 0xC0,
            ";" => 0xBA,
            "=" => 0xBB,
            "," => 0xBC,
            "-" => 0xBD,
            "." => 0xBE,
            "/" => 0xBF,
            "[" => 0xDB,
            "\\" => 0xDC,
            "]" => 0xDD,
            "'" => 0xDE,
            "up" => 0x26,
            "down" => 0x28,
            "left" => 0x25,
            "right" => 0x27,
            p if p.len() == 1 && p.as_bytes()[0].is_ascii_alphanumeric() => {
                p.to_uppercase().as_bytes()[0] as u32
            }
            p => match p.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()) {
                Some(n @ 1..=24) => 0x6F + n,
                _ => return None,
            },
        };
        if key.replace(vk).is_some() {
            return None;
        }
    }
    // A bare letter would swallow normal typing everywhere.
    key.filter(|k| mods & !SHIFT != 0 || (0x70..=0x87).contains(k))
        .map(|k| (mods, k))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_and_overrides() {
        let c = Config::parse("Opacity=5\n;font=No\nfont_size=x\naccent=#00ff00\nauto_hide=yes\ntext=zz\nidle=a=b\nghost=yes");
        assert_eq!(
            (
                c.opacity,
                c.font.as_str(),
                c.font_size,
                c.accent,
                c.auto_hide
            ),
            (20, "Segoe UI", 13, 0xFF00, true)
        );
        assert_eq!((c.text, c.idle.as_str()), (0xF3EEE3, "a=b"));
        assert_eq!(c.suggest, Sources::ALL);
        assert!(!Config::parse("suggest=words").suggest.history);
        assert!(c.web_extensions.contains(&".dev".to_string()));
        assert!(c.ghost);
        assert!(!Config::default().ghost);
        assert!(!Config::parse("ghost=no").ghost);
        assert!(!Config::default().allow_alt_tab);
        assert!(Config::parse("allow_alt_tab=yes").allow_alt_tab);
        assert!(!Config::parse("allow_alt_tab=0").allow_alt_tab);
        let json: Config = serde_json::from_str(r#"{"allow_alt_tab":true}"#).unwrap();
        assert!(json.allow_alt_tab);
        assert!(!serde_json::from_str::<Config>("{}").unwrap().allow_alt_tab);
    }
    #[test]
    fn notes_keep_their_old_name_in_the_file() {
        let c: Config = serde_json::from_str(r#"{"jot":false,"jot_hotkey":"Alt+N"}"#).unwrap();
        assert_eq!((c.notes, c.notes_hotkey.as_str()), (false, "Alt+N"));
        let text = serde_json::to_string(&c).unwrap();
        assert!(
            text.contains(r#""jot":false,"jot_hotkey":"Alt+N""#),
            "{text}"
        );
        let old = Config::parse("jot=0\njot_hotkey=Alt+N");
        assert_eq!((old.notes, old.notes_hotkey.as_str()), (false, "Alt+N"));
    }
    #[test]
    fn hotkeys() {
        assert_eq!(hotkey("Win+Q"), Some((WIN, 0x51)));
        assert_eq!(hotkey("Win+L"), Some((WIN, 0x4C)));
        assert!(!Config::default().take_hotkey);
        assert_eq!(hotkey("ctrl + alt + space"), Some((CTRL | ALT, 0x20)));
        assert_eq!(hotkey("Ctrl+;"), Some((CTRL, 0xBA)));
        assert_eq!(hotkey("F12"), Some((0, 0x7B)));
        for bad in ["", "Q", "Shift+Q", "Win", "Win+Q+R", "Win+F25", "Win+é"] {
            assert_eq!(hotkey(bad), None, "{bad}")
        }
    }
}
