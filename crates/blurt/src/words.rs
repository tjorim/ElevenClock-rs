//! The word library and its on-disk format, which is compatible with `.qrs` word packs.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Show {
    #[default]
    Normal,
    Minimized,
    Maximized,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Word {
    /// Comma-separated aliases.
    pub name: String,
    pub target: String,
    pub params: String,
    pub dir: String,
    pub notes: String,
    pub show: Show,
    pub admin: bool,
    /// Keys we do not understand, kept so that a round trip loses nothing.
    pub extra: Vec<(String, String)>,
}

impl Word {
    pub fn aliases(&self) -> impl Iterator<Item = &str> {
        self.name.split(',').map(str::trim).filter(|s| !s.is_empty())
    }
    pub fn answers_to(&self, name: &str) -> bool {
        self.aliases().any(|a| a.to_lowercase() == name.to_lowercase())
    }
    pub fn guid(&self) -> Option<&str> {
        self.extra.iter().find(|(k, v)| k.eq_ignore_ascii_case("guid") && !v.is_empty()).map(|(_, v)| v.as_str())
    }
    /// True if running this word without arguments should ask for some.
    pub fn wants_input(&self) -> bool {
        [&self.target, &self.params].iter().any(|s| s.contains("$W$") || s.contains("$I$"))
    }
}

/// Decode a text file: UTF-16 or UTF-8 with BOM, plain UTF-8, else Windows-1252.
pub fn decode(bytes: &[u8]) -> String {
    let utf16 = |b: &[u8], f: fn([u8; 2]) -> u16| {
        String::from_utf16_lossy(&b.chunks_exact(2).map(|c| f([c[0], c[1]])).collect::<Vec<_>>())
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, u16::from_be_bytes),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => match std::str::from_utf8(bytes) {
            Ok(s) => s.to_owned(),
            Err(_) => bytes.iter().map(|&b| cp1252(b)).collect(),
        },
    }
}

fn cp1252(b: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘',
        '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
    ];
    if (0x80..0xA0).contains(&b) { HIGH[b as usize - 0x80] } else { b as char }
}

pub fn parse(text: &str) -> Vec<Word> {
    let mut out = Vec::new();
    let mut current: Option<(String, Vec<(String, String)>)> = None;
    for line in text.lines() {
        let line = line.trim();
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            out.extend(current.take().and_then(build));
            current = Some((name.trim().to_owned(), Vec::new()));
        } else if let (Some((_, fields)), Some((k, v))) = (&mut current, line.split_once('=')) {
            fields.push((k.trim().to_owned(), v.trim().to_owned()));
        }
    }
    out.extend(current.and_then(build));
    out
}

fn quoted(v: &str) -> Option<&str> {
    v.strip_prefix('"')?.strip_suffix('"')
}

fn build((name, fields): (String, Vec<(String, String)>)) -> Option<Word> {
    let is_text = |k: &str| ["filename", "path", "params", "notes"].contains(&k.to_lowercase().as_str());
    // Newer packs wrap every text field in quotes; older ones wrap none. Only unwrap when all are
    // wrapped, so that an old `Params="C:\a b.txt"` keeps the quotes it needs.
    let wrapped = fields.iter().filter(|(k, _)| is_text(k)).all(|(_, v)| quoted(v).is_some());
    let mut w = Word { name, ..Default::default() };
    for (k, v) in fields {
        let text = || if wrapped { quoted(&v).unwrap_or(&v).to_owned() } else { v.clone() };
        match k.to_lowercase().as_str() {
            "filename" => w.target = text(),
            "path" => w.dir = text(),
            "params" => w.params = text(),
            "notes" => w.notes = text(),
            // These are the Win32 SW_* numbers.
            "startmode" => {
                w.show = match v.as_str() {
                    "3" => Show::Maximized,
                    "2" | "6" | "7" => Show::Minimized,
                    _ => Show::Normal,
                }
            }
            "blurtadmin" => w.admin = v == "1",
            _ => w.extra.push((k, v)),
        }
    }
    (w.aliases().next().is_some() && !w.target.is_empty()).then_some(w)
}

pub fn serialize(words: &[Word]) -> String {
    let clean = |s: &str| s.replace(['\r', '\n'], " ");
    let mut o = String::new();
    for w in words {
        let mode = match w.show {
            Show::Normal => 5,
            Show::Minimized => 7,
            Show::Maximized => 3,
        };
        o += &format!(
            "[{}]\r\nFilename=\"{}\"\r\nPath=\"{}\"\r\nParams=\"{}\"\r\nNotes=\"{}\"\r\nStartMode={mode}\r\n",
            clean(&w.name), clean(&w.target), clean(&w.dir), clean(&w.params), clean(&w.notes)
        );
        if w.admin {
            o += "BlurtAdmin=1\r\n";
        }
        for (k, v) in &w.extra {
            o += &format!("{k}={v}\r\n");
        }
    }
    o
}

/// Add imported words. One with the same GUID as a word we have replaces it, so importing a newer
/// pack updates; exact duplicates are skipped. Returns how many were added and updated.
pub fn merge(library: &mut Vec<Word>, incoming: Vec<Word>) -> (usize, usize) {
    let (before, mut updated) = (library.len(), 0);
    for w in incoming {
        if let Some(old) = w.guid().and_then(|g| library.iter_mut().find(|l| l.guid() == Some(g))) {
            if *old != w {
                *old = w;
                updated += 1;
            }
            continue;
        }
        let dup = library.iter().any(|l| {
            l.name.eq_ignore_ascii_case(&w.name) && l.target == w.target && l.params == w.params && l.dir == w.dir
        });
        if !dup {
            library.push(w);
        }
    }
    (library.len() - before, updated)
}

pub const STARTER: &str = r#"[g]
Filename="https://www.google.com/search?q=$W$"
Notes="Search Google for"
[wiki]
Filename="https://en.wikipedia.org/w/index.php?search=$W$"
Notes="Look up on Wikipedia"
[np,notepad]
Filename="notepad.exe"
Notes="Plain text editor"
[calc]
Filename="calc.exe"
Notes="Calculator"
[clip]
Filename="@copy@"
Params="$I$"
Notes="Text to put on the clipboard"
[cal]
Filename="@calendar@"
Notes="Month view"
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_keeps_everything() {
        let w = Word {
            name: "a,b".into(), target: "x.exe".into(), params: r#""c d" "e""#.into(), dir: r"C:\x y".into(),
            notes: "n=1".into(), show: Show::Minimized, admin: true, extra: vec![("GUID".into(), "{1}".into())],
        };
        assert_eq!(parse(&serialize(&[w.clone(), w.clone()])), vec![w.clone(), w]);
    }
    #[test]
    fn old_unquoted_style() {
        let w = &parse("[X]\nFilename=iexplore\nPath=\nParams=\"C:\\a b.txt\"\nNotes=hi\nStartMode=3")[0];
        assert_eq!((w.params.as_str(), w.show), ("\"C:\\a b.txt\"", Show::Maximized));
    }
    #[test]
    fn urls_with_equals_and_junk_sections() {
        let v = parse("junk\n[]\nFilename=\"a\"\n[empty]\n[ok]\nFilename=\"http://x/?a=b&c=$W$\"");
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].target, "http://x/?a=b&c=$W$");
        assert!(v[0].wants_input());
    }
    #[test]
    fn aliases_ignore_case() {
        let w = &parse("[Define, ?]\nFilename=x")[0];
        assert!(w.answers_to("DEFINE") && w.answers_to("?") && !w.answers_to("def"));
    }
    #[test]
    fn decodes_encodings() {
        assert_eq!(decode(&[0xFF, 0xFE, b'h', 0, 0xE9, 0]), "hé");
        assert_eq!(decode(b"\xEF\xBB\xBFhi"), "hi");
        assert_eq!(decode("é".as_bytes()), "é");
        assert_eq!(decode(&[0x80, 0xE9]), "€é");
    }
    #[test]
    fn merge_skips_duplicates() {
        let mut lib = parse(STARTER);
        assert_eq!(lib.len(), 6);
        assert_eq!(merge(&mut lib, parse(STARTER)), (0, 0));
        assert_eq!(merge(&mut lib, parse("[g]\nFilename=other")), (1, 0));
        let old = parse("[a]\nFilename=1\nGUID={X}\n[b]\nFilename=1\nGUID=");
        let mut lib = old.clone();
        assert_eq!(merge(&mut lib, parse("[a2]\nFilename=2\nGUID={X}\n[c]\nFilename=3\nGUID=")), (1, 1));
        assert_eq!(lib.iter().map(|w| w.name.as_str()).collect::<Vec<_>>(), ["a2", "b", "c"]);
    }
}
