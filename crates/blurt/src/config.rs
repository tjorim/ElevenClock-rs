//! `blurt.ini`: read by Blurt, edited by the user. A program that contains Blurt can change one value in
//! it, which leaves the rest of the file as the user wrote it.

use crate::complete::Sources;

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub hotkey: String,
    pub jot: bool,
    pub jot_hotkey: String,
    pub font: String,
    pub font_size: i32,
    pub background: u32,
    pub text: u32,
    pub accent: u32,
    pub opacity: u8,
    pub idle_opacity: u8,
    pub idle: String,
    pub auto_hide: bool,
    pub stay_on_top: bool,
    pub locked: bool,
    pub chase_cursor: bool,
    pub web_extensions: Vec<String>,
    pub suggest: Sources,
}

pub const DEFAULT: &str = "\
; Blurt options. Save this file, then run \"reload\" in Blurt.
; If a hotkey is taken, Blurt tries Alt (bar) or Win+Shift (jot) with the same letter.
hotkey=Win+Q
jot_hotkey=Win+J
; 0 turns Jot off. Your notes stay where they are.
jot=1

font=Segoe UI
font_size=13
background=#1D2A2E
text=#F3EEE3
accent=#FF7A59
; Percent, 20 to 100
opacity=100
idle_opacity=85

; Fields: {time} {time12} {seconds} {date} {isodate} {week} {dayofyear}
; {days:MM/DD} {cpu} {mem} {battery} {host} {user}
idle={time}   {date}   cpu {cpu}   mem {mem}

auto_hide=0
stay_on_top=1
locked=0
chase_cursor=0

; What to suggest while typing. Remove any you do not want.
suggest=history, words, commands, files

; Typing name.ext opens a browser for these endings
web_extensions=.com,.net,.org,.edu,.gov,.io,.co,.dev,.app,.ai,.ly,.ms,.de,.uk,.nl,.eu,.fr,.jp
";

impl Default for Config {
    fn default() -> Self {
        Config {
            hotkey: String::new(), jot: true, jot_hotkey: String::new(), font: String::new(), font_size: 13, background: 0x1D2A2E,
            text: 0xF3EEE3, accent: 0xFF7A59, opacity: 100, idle_opacity: 85, idle: String::new(), auto_hide: false,
            stay_on_top: true, locked: false, chase_cursor: false, web_extensions: vec![], suggest: Sources::ALL,
        }
        .with(DEFAULT)
    }
}

impl Config {
    pub fn parse(text: &str) -> Self { Self::default().with(text) }

    fn with(mut self, text: &str) -> Self {
        for (k, v) in pairs(text) {
            let on = || matches!(v.to_lowercase().as_str(), "1" | "yes" | "true" | "on");
            let color = |old| v.strip_prefix('#').filter(|h| h.len() == 6).and_then(|h| u32::from_str_radix(h, 16).ok()).unwrap_or(old);
            let pct = |old| v.parse().map_or(old, |n: i64| n.clamp(20, 100) as u8);
            match k.to_lowercase().as_str() {
                "hotkey" => self.hotkey = v.into(),
                "jot" => self.jot = on(),
                "jot_hotkey" => self.jot_hotkey = v.into(),
                "font" if !v.is_empty() => self.font = v.into(),
                "font_size" => self.font_size = v.parse().map_or(self.font_size, |n: i32| n.clamp(6, 72)),
                "background" => self.background = color(self.background),
                "text" => self.text = color(self.text),
                "accent" => self.accent = color(self.accent),
                "opacity" => self.opacity = pct(self.opacity),
                "idle_opacity" => self.idle_opacity = pct(self.idle_opacity),
                "idle" => self.idle = v.into(),
                "auto_hide" => self.auto_hide = on(),
                "stay_on_top" => self.stay_on_top = on(),
                "locked" => self.locked = on(),
                "chase_cursor" => self.chase_cursor = on(),
                "suggest" => self.suggest = Sources::parse(v),
                "web_extensions" => {
                    self.web_extensions = v.split(',').map(|s| s.trim().to_lowercase()).filter(|s| s.len() > 1 && s.starts_with('.')).collect()
                }
                _ => {}
            }
        }
        self
    }
}

pub fn pairs(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.lines().filter(|l| !l.trim_start().starts_with(';')).filter_map(|l| l.split_once('=')).map(|(k, v)| (k.trim(), v.trim()))
}

/// The same text with one value changed, in the line that decides it, or on a new line if there is none.
pub fn set(text: &str, key: &str, value: &str) -> String {
    let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_owned).collect();
    let decides = |l: &String| pairs(l).any(|p| p.0.eq_ignore_ascii_case(key));
    if let Some(l) = lines.iter_mut().rfind(|l| decides(l)) {
        let end = &l[l.trim_end_matches(['\r', '\n']).len()..].to_owned();
        let name = l.split('=').next().unwrap_or(key).to_owned();
        *l = format!("{name}={value}{end}");
    } else {
        let gap = if text.is_empty() || text.ends_with('\n') { "" } else { "\r\n" };
        lines.push(format!("{gap}{key}={value}\r\n"));
    }
    lines.concat()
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
            "alt" => { mods |= ALT; continue }
            "ctrl" | "control" => { mods |= CTRL; continue }
            "shift" => { mods |= SHIFT; continue }
            "win" => { mods |= WIN; continue }
            "space" => 0x20, "insert" => 0x2D, "home" => 0x24, "end" => 0x23, "pause" => 0x13, "`" => 0xC0, ";" => 0xBA, "=" => 0xBB, "," => 0xBC, "-" => 0xBD, "." => 0xBE, "/" => 0xBF,
            "[" => 0xDB, "\\" => 0xDC, "]" => 0xDD, "'" => 0xDE, "up" => 0x26, "down" => 0x28, "left" => 0x25, "right" => 0x27,
            p if p.len() == 1 && p.as_bytes()[0].is_ascii_alphanumeric() => p.to_uppercase().as_bytes()[0] as u32,
            p => match p.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()) { Some(n @ 1..=24) => 0x6F + n, _ => return None },
        };
        if key.replace(vk).is_some() { return None }
    }
    // A bare letter would swallow normal typing everywhere.
    key.filter(|k| mods & !SHIFT != 0 || (0x70..=0x87).contains(k)).map(|k| (mods, k))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_and_overrides() {
        let c = Config::parse("opacity=5\n;font=No\nfont_size=x\naccent=#00ff00\nauto_hide=yes\ntext=zz\nidle=a=b");
        assert_eq!((c.opacity, c.font.as_str(), c.font_size, c.accent, c.auto_hide), (20, "Segoe UI", 13, 0xFF00, true));
        assert_eq!((c.text, c.idle.as_str()), (0xF3EEE3, "a=b"));
        assert_eq!(c.suggest, Sources::ALL);
        assert!(!Config::parse("suggest=words").suggest.history);
        assert!(c.web_extensions.contains(&".dev".to_string()));
    }
    #[test]
    fn one_value_changes_and_the_rest_stays() {
        let mine = "; mine\r\n;jot=9\r\njot=1\r\nfont = Arial\r\nJot = yes\r\nidle=a=b";
        let new = set(mine, "jot", "0");
        assert_eq!(new, "; mine\r\n;jot=9\r\njot=1\r\nfont = Arial\r\nJot =0\r\nidle=a=b");
        assert!(Config::parse(mine).jot && !Config::parse(&new).jot);
        assert_eq!(set(mine, "auto_hide", "1"), format!("{mine}\r\nauto_hide=1\r\n"));
        assert_eq!(set(&set("", "jot", "0"), "jot", "1"), "jot=1\r\n");
        for (key, value) in [("jot", "0"), ("auto_hide", "1")] {
            let changed = set(DEFAULT, key, value);
            assert_eq!(changed.lines().filter(|l| !DEFAULT.lines().any(|d| d == *l)).count(), 1);
            assert_ne!(Config::parse(&changed), Config::default());
        }
    }
    #[test]
    fn hotkeys() {
        assert_eq!(hotkey("Win+Q"), Some((WIN, 0x51)));
        assert_eq!(hotkey("ctrl + alt + space"), Some((CTRL | ALT, 0x20)));
        assert_eq!(hotkey("Ctrl+;"), Some((CTRL, 0xBA)));
        assert_eq!(hotkey("F12"), Some((0, 0x7B)));
        for bad in ["", "Q", "Shift+Q", "Win", "Win+Q+R", "Win+F25", "Win+é"] { assert_eq!(hotkey(bad), None, "{bad}") }
    }
}
