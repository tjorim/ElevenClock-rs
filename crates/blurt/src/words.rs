//! The word library, and the `.qrs` word packs it can be imported from and exported to.

use std::collections::HashSet;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Show {
    #[default]
    Normal,
    Minimized,
    Maximized,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Word {
    /// Comma-separated aliases.
    pub name: String,
    pub target: String,
    pub params: String,
    pub dir: String,
    pub notes: String,
    pub show: Show,
    pub admin: bool,
    /// Run as another user. SlickRun's key for it is `RunAsAny`.
    pub other_user: bool,
    /// Keys of a word pack that we do not understand, kept so that a round trip loses nothing.
    pub extra: Vec<(String, String)>,
}

impl Word {
    pub fn aliases(&self) -> impl Iterator<Item = &str> {
        self.name
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }
    pub fn answers_to(&self, name: &str) -> bool {
        self.aliases()
            .any(|a| a.to_lowercase() == name.to_lowercase())
    }
    pub fn guid(&self) -> Option<&str> {
        self.extra
            .iter()
            .find(|(k, v)| k.eq_ignore_ascii_case("guid") && !v.is_empty())
            .map(|(_, v)| v.as_str())
    }
    /// SlickRun's keys, other than `0`: `UseRunAs` is administrator, `RunAsAny` is another user.
    pub fn apply_run_as(&mut self) {
        if self
            .extra
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("UseRunAs") && v != "0")
        {
            self.admin = true;
            self.other_user = false;
        } else if self
            .extra
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("RunAsAny") && v != "0")
        {
            self.other_user = true;
            self.admin = false;
        }
        if !self.admin {
            self.extra
                .retain(|(k, _)| !k.eq_ignore_ascii_case("UseRunAs"));
        }
        if !self.other_user {
            self.extra
                .retain(|(k, _)| !k.eq_ignore_ascii_case("RunAsAny"));
        }
    }
    /// Drop the SlickRun keys that would turn a run-as choice back on.
    pub fn set_run_as(&mut self, admin: bool, other_user: bool) {
        self.admin = admin;
        self.other_user = other_user && !admin;
        if !self.admin {
            self.extra
                .retain(|(k, _)| !k.eq_ignore_ascii_case("UseRunAs"));
        }
        if !self.other_user {
            self.extra
                .retain(|(k, _)| !k.eq_ignore_ascii_case("RunAsAny"));
        }
    }
    /// True if running this word without arguments should ask for some.
    pub fn wants_input(&self) -> bool {
        [&self.target, &self.params].iter().any(|s| {
            let u = s.to_ascii_uppercase();
            u.contains("$W$") || u.contains("$I$")
        })
    }
}

/// Why this word cannot be saved, if it cannot.
pub fn problem(w: &Word) -> Option<String> {
    if w.aliases().next().is_none() || w.target.is_empty() {
        return Some("A word needs a name and something to open.".into());
    }
    if w.aliases().any(|a| a.contains(char::is_whitespace))
        || w.name.contains(['[', ']'])
        || w.name.starts_with('=')
    {
        return Some("Names cannot contain spaces or square brackets, or start with =.".into());
    }
    w.aliases()
        .find(|a| {
            crate::engine::BUILTINS
                .iter()
                .any(|b| b.0.eq_ignore_ascii_case(a))
        })
        .map(|a| format!("\"{a}\" is one of the bar's own commands. Pick another name."))
}

/// For each word, its names that another word has too. That is allowed: typing such a name runs them all.
pub fn shared(words: &[Word]) -> Vec<Vec<String>> {
    let names = |w: &Word| {
        w.aliases()
            .map(str::to_lowercase)
            .collect::<std::collections::BTreeSet<_>>()
    };
    let mut users = std::collections::HashMap::new();
    for name in words.iter().flat_map(names) {
        *users.entry(name).or_insert(0) += 1
    }
    words
        .iter()
        .map(|w| names(w).into_iter().filter(|n| users[n] > 1).collect())
        .collect()
}

/// Put `new` in the place of `old`. Without `old` it is added; without `new`, `old` goes.
/// None if `old` is not there any more.
pub fn change(mut words: Vec<Word>, old: Option<&Word>, new: Option<Word>) -> Option<Vec<Word>> {
    let Some(old) = old else {
        words.extend(new);
        return Some(words);
    };
    let at = words.iter().position(|w| w == old)?;
    match new {
        Some(w) => words[at] = w,
        None => {
            words.remove(at);
        }
    }
    Some(words)
}

/// Decode a text file: UTF-16 or UTF-8 with BOM, plain UTF-8, else Windows-1252.
pub fn decode(bytes: &[u8]) -> String {
    let utf16 = |b: &[u8], f: fn([u8; 2]) -> u16| {
        String::from_utf16_lossy(
            &b.as_chunks::<2>()
                .0
                .iter()
                .map(|c| f(*c))
                .collect::<Vec<_>>(),
        )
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
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        'ž', 'Ÿ',
    ];
    if (0x80..0xA0).contains(&b) {
        HIGH[b as usize - 0x80]
    } else {
        b as char
    }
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
    let is_text =
        |k: &str| ["filename", "path", "params", "notes"].contains(&k.to_lowercase().as_str());
    // Newer packs wrap every text field in quotes; older ones wrap none. Only unwrap when all are
    // wrapped, so that an old `Params="C:\a b.txt"` keeps the quotes it needs.
    let wrapped = fields
        .iter()
        .filter(|(k, _)| is_text(k))
        .all(|(_, v)| quoted(v).is_some());
    let mut w = Word {
        name,
        ..Default::default()
    };
    for (k, v) in fields {
        let text = || {
            if wrapped {
                quoted(&v).unwrap_or(&v).to_owned()
            } else {
                v.clone()
            }
        };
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
    w.apply_run_as();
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
        if w.other_user {
            o += "RunAsAny=-1\r\n";
        }
        for (k, v) in &w.extra {
            // Turning a choice off must not leave a line that would turn it on again.
            if !w.admin && k.eq_ignore_ascii_case("UseRunAs") {
                continue;
            }
            if k.eq_ignore_ascii_case("RunAsAny") {
                continue;
            }
            o += &format!("{k}={v}\r\n");
        }
    }
    o
}

/// What to do with imported words that clash with ones we have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    Mine,
    Theirs,
    Both,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Merged {
    pub words: Vec<Word>,
    pub added: usize,
    pub replaced: usize,
    pub kept: usize,
    pub same: usize,
}

/// Equal for two words that do the same thing under the same name: nothing worth asking about.
fn doing(w: &Word) -> (String, &str, &str, &str) {
    (w.name.to_lowercase(), &w.target, &w.params, &w.dir)
}

/// The names and IDs of a list of words, so that a large import need not compare every word with every other.
struct Known<'a> {
    names: HashSet<String>,
    guids: HashSet<&'a str>,
}
impl<'a> Known<'a> {
    fn of(words: &'a [Word]) -> Self {
        Self {
            names: words
                .iter()
                .flat_map(Word::aliases)
                .map(str::to_lowercase)
                .collect(),
            guids: words.iter().filter_map(Word::guid).collect(),
        }
    }
    fn has_name(&self, name: &str) -> bool {
        self.names.contains(&name.to_lowercase())
    }
    /// One of the words is another version of this one.
    fn has_version(&self, w: &Word) -> bool {
        w.guid().is_some_and(|g| self.guids.contains(g))
    }
    /// One of the words answers to a name of this one, or is another version of it.
    fn clash(&self, w: &Word) -> bool {
        self.has_version(w) || w.aliases().any(|n| self.has_name(n))
    }
}

/// Names of the imported words that need a decision.
pub fn clashes(mine: &[Word], incoming: &[Word]) -> Vec<String> {
    let (known, done) = (
        Known::of(mine),
        mine.iter().map(doing).collect::<HashSet<_>>(),
    );
    incoming
        .iter()
        .filter(|w| !done.contains(&doing(w)) && known.clash(w))
        .map(|w| w.name.clone())
        .collect()
}

/// Clashes are judged against `mine` only: a pack may hold two words of one name on purpose.
pub fn merge(mine: &[Word], incoming: Vec<Word>, keep: Keep) -> Merged {
    let mut r = Merged {
        words: mine.to_vec(),
        ..Default::default()
    };
    let (known, mut done) = (
        Known::of(mine),
        mine.iter().map(doing).collect::<HashSet<_>>(),
    );
    let mut new: Vec<Word> = Vec::new();
    for w in &incoming {
        let what = doing(w);
        if done.contains(&what) {
            r.same += 1;
            continue;
        }
        let mut word = w.clone();
        match (known.clash(w), keep) {
            (false, _) => r.added += 1,
            (true, Keep::Mine) => {
                r.kept += 1;
                continue;
            }
            (true, Keep::Both) => {
                // Two words with one ID would confuse the next import.
                word.extra.retain(|(k, _)| !k.eq_ignore_ascii_case("guid"));
                r.added += 1;
            }
            (true, Keep::Theirs) => r.replaced += 1,
        }
        done.insert(what);
        new.push(word);
    }
    if keep == Keep::Theirs {
        let taken = Known::of(&new);
        for m in &mut r.words {
            let version = taken.has_version(m);
            // Give up only the names the new words take: `np,notepad` still answers to `np`.
            let left: Vec<&str> = m
                .aliases()
                .filter(|a| !version && !taken.has_name(a))
                .collect();
            if left.len() < m.aliases().count() {
                m.name = left.join(",")
            }
        }
    }
    r.words.retain(|m| m.aliases().next().is_some());
    r.words.extend(new);
    r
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
    fn one_word_changes_and_the_order_stays() {
        let mine = parse("[a]\nFilename=1\n[b]\nFilename=2\n[c]\nFilename=3");
        let names = |w: Option<Vec<Word>>| {
            w.map(|w| {
                w.iter()
                    .map(|w| w.name.clone())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
        };
        let d = Word {
            name: "d".into(),
            target: "4".into(),
            ..Default::default()
        };
        assert_eq!(
            names(change(mine.clone(), Some(&mine[1]), Some(d.clone()))).as_deref(),
            Some("a d c")
        );
        assert_eq!(
            names(change(mine.clone(), Some(&mine[1]), None)).as_deref(),
            Some("a c")
        );
        assert_eq!(
            names(change(mine.clone(), None, Some(d.clone()))).as_deref(),
            Some("a b c d")
        );
        assert_eq!(change(mine, Some(&d), None), None);
    }
    #[test]
    fn names_that_several_words_have() {
        let words = parse("[np,Notepad]\nFilename=1\n[b,b]\nFilename=2\n[NOTEPAD, x]\nFilename=3\n[np]\nFilename=4");
        assert_eq!(
            shared(&words),
            [vec!["notepad", "np"], vec![], vec!["notepad"], vec!["np"]]
        );
        assert!(shared(&parse(STARTER)).iter().all(Vec::is_empty));
    }
    #[test]
    fn a_word_that_could_not_be_typed_is_refused() {
        let word = |name: &str, target: &str| Word {
            name: name.into(),
            target: target.into(),
            ..Default::default()
        };
        assert_eq!(problem(&word("np,notepad", "notepad.exe")), None);
        for w in [
            word("", "x"),
            word(" , ", "x"),
            word("a", ""),
            word("a b", "x"),
            word("a]", "x"),
            word("=a", "x"),
            word("a,Quit", "x"),
        ] {
            assert!(problem(&w).is_some(), "{w:?}");
        }
    }

    #[test]
    fn round_trip_keeps_everything() {
        let w = Word {
            name: "a,b".into(),
            target: "x.exe".into(),
            params: r#""c d" "e""#.into(),
            dir: r"C:\x y".into(),
            notes: "n=1".into(),
            show: Show::Minimized,
            admin: true,
            extra: vec![("GUID".into(), "{1}".into())],
            ..Default::default()
        };
        assert_eq!(
            parse(&serialize(&[w.clone(), w.clone()])),
            vec![w.clone(), w]
        );
    }
    #[test]
    fn old_unquoted_style() {
        let w =
            &parse("[X]\nFilename=iexplore\nPath=\nParams=\"C:\\a b.txt\"\nNotes=hi\nStartMode=3")
                [0];
        assert_eq!(
            (w.params.as_str(), w.show),
            ("\"C:\\a b.txt\"", Show::Maximized)
        );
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
    fn slickrun_run_as_administrator_is_kept() {
        let w = &parse("[a]\nFilename=x\nUseRunAs=-1")[0];
        assert!(w.admin);
        assert!(w.extra.iter().any(|(k, v)| k == "UseRunAs" && v == "-1"));
        assert!(!parse("[a]\nFilename=x\nUseRunAs=0")[0].admin);
        assert!(parse("[a]\nFilename=x\nBlurtAdmin=1")[0].admin);
        let mut off = w.clone();
        off.admin = false;
        off.extra
            .retain(|(k, _)| !k.eq_ignore_ascii_case("UseRunAs"));
        assert!(!off.admin);
        let pack = serialize(&[off]);
        assert!(!pack.to_lowercase().contains("userunas") && !pack.contains("BlurtAdmin"));
        assert!(!parse(&pack)[0].admin);
        // A pack exported by SlickRun itself uses this key, with or without BlurtAdmin.
        let again = parse(&serialize(std::slice::from_ref(w)));
        assert!(again[0].admin);
        let other = &parse("[a]\nFilename=x\nRunAsAny=-1")[0];
        assert!(other.other_user && !other.admin);
        let pack = serialize(std::slice::from_ref(other));
        assert!(pack.contains("RunAsAny=-1"));
        let again = parse(&pack);
        assert!(again[0].other_user && !again[0].admin);
        let mut current = other.clone();
        current.set_run_as(false, false);
        assert!(!parse(&serialize(&[current]))[0].other_user);
        // Exact format exported by SlickRun 4.6.1 (UTF-8 BOM, StartMode=1, UseRunAs=-1 / RunAsAny=-1).
        let exported = b"\xEF\xBB\xBF[adm]\r\nFilename=\"cmd.exe\"\r\nGUID={11111111-2222-3333-4444-555555555555}\r\nStartMode=1\r\nUseRunAs=-1\r\n[other]\r\nFilename=\"cmd.exe\"\r\nStartMode=1\r\nRunAsAny=-1\r\n";
        let words = parse(&decode(exported));
        assert_eq!(words.len(), 2);
        assert!(words[0].admin && !words[0].other_user && words[0].show == Show::Normal);
        assert!(words[1].other_user && !words[1].admin && words[1].show == Show::Normal);
    }
    #[test]
    fn decodes_encodings() {
        assert_eq!(decode(&[0xFF, 0xFE, b'h', 0, 0xE9, 0]), "hé");
        assert_eq!(decode(b"\xEF\xBB\xBFhi"), "hi");
        assert_eq!(decode("é".as_bytes()), "é");
        assert_eq!(decode(&[0x80, 0xE9]), "€é");
    }
    fn pack(items: &[(&str, &str, &str)]) -> Vec<Word> {
        parse(
            &items
                .iter()
                .map(|(n, f, g)| format!("[{n}]\nFilename={f}\nGUID={g}\n"))
                .collect::<String>(),
        )
    }
    fn show(w: &[Word]) -> Vec<String> {
        w.iter()
            .map(|w| format!("{}={}", w.name, w.target))
            .collect()
    }

    #[test]
    fn importing_the_same_pack_changes_nothing() {
        let lib = parse(STARTER);
        assert!(clashes(&lib, &lib).is_empty());
        let r = merge(&lib, lib.clone(), Keep::Theirs);
        assert_eq!((r.words.len(), r.same, r.added), (6, 6, 0));
    }
    #[test]
    fn clashes_by_name_alias_and_id() {
        let mine = pack(&[
            ("np,Notepad", "n", ""),
            ("g", "1", ""),
            ("mine", "x", "{A}"),
            ("same", "s", ""),
        ]);
        let inc = pack(&[
            ("notepad", "m", ""),
            ("G", "2", ""),
            ("renamed", "y", "{A}"),
            ("same", "s", ""),
            ("new", "z", ""),
        ]);
        assert_eq!(clashes(&mine, &inc), ["notepad", "G", "renamed"]);
        let go = |k| merge(&mine, inc.clone(), k);

        let r = go(Keep::Mine);
        assert_eq!(
            show(&r.words),
            ["np,Notepad=n", "g=1", "mine=x", "same=s", "new=z"]
        );
        assert_eq!((r.added, r.replaced, r.kept, r.same), (1, 0, 3, 1));

        let r = go(Keep::Theirs);
        assert_eq!(
            show(&r.words),
            ["np=n", "same=s", "notepad=m", "G=2", "renamed=y", "new=z"]
        );
        assert_eq!((r.added, r.replaced, r.kept, r.same), (1, 3, 0, 1));
        assert!(clashes(&r.words, &inc).is_empty());

        let r = go(Keep::Both);
        assert_eq!((r.words.len(), r.added), (8, 4));
        assert_eq!(
            r.words.iter().filter(|w| w.guid() == Some("{A}")).count(),
            1
        );
        // Importing once more finds nothing new to ask or add.
        assert!(clashes(&r.words, &inc).is_empty());
        assert_eq!(merge(&r.words, inc.clone(), Keep::Both).words.len(), 8);
    }
    #[test]
    fn a_pack_may_repeat_a_name() {
        let r = merge(
            &pack(&[("a", "0", "")]),
            pack(&[("a", "1", ""), ("a", "2", "")]),
            Keep::Theirs,
        );
        assert_eq!(show(&r.words), ["a=1", "a=2"]);
    }
    /// There is no time limit to miss on a busy machine: comparing every word with every other would take minutes here.
    #[test]
    fn a_large_pack_is_not_compared_word_by_word() {
        let word = |i: usize, target: &str| Word {
            name: format!("Word{i},alias{i}"),
            target: format!("{target}{i}"),
            extra: vec![("GUID".into(), format!("{{{i}}}"))],
            ..Default::default()
        };
        let n = 20_000;
        let mine: Vec<_> = (0..n).map(|i| word(i, "a")).collect();
        // One half clashes, the other half is new.
        let inc: Vec<_> = (n / 2..n + n / 2).map(|i| word(i, "b")).collect();
        assert_eq!(clashes(&mine, &inc).len(), n / 2);
        let r = merge(&mine, inc.clone(), Keep::Theirs);
        assert_eq!(
            (r.words.len(), r.added, r.replaced),
            (n + n / 2, n / 2, n / 2)
        );
        assert_eq!(merge(&r.words, inc, Keep::Theirs).same, n);
    }
}
