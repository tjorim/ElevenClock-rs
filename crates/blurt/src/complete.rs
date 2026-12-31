//! Inline suggestions and the small editing helpers used by the bar.
use crate::{engine::BUILTINS, history::History, words::Word};
use std::collections::HashSet;

pub fn starts_with_ci(s: &str, prefix: &str) -> bool {
    let mut c = s.chars().flat_map(char::to_lowercase);
    prefix
        .chars()
        .flat_map(char::to_lowercase)
        .all(|p| c.next() == Some(p))
}

/// Names a person might type; words starting with `_` are event hooks and stay hidden.
fn visible(words: &[Word]) -> impl Iterator<Item = &str> {
    words
        .iter()
        .flat_map(Word::aliases)
        .filter(|a| !a.starts_with('_'))
}
/// All visible names, sorted.
pub fn names(words: &[Word]) -> Vec<&str> {
    let mut v: Vec<&str> = visible(words).collect();
    v.sort_by_cached_key(|s| s.to_lowercase());
    v.dedup();
    v
}

/// Where suggestions may come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Sources {
    pub history: bool,
    pub words: bool,
    pub commands: bool,
    pub files: bool,
}

impl Default for Sources {
    fn default() -> Self {
        Self::ALL
    }
}
impl Sources {
    pub const ALL: Self = Sources {
        history: true,
        words: true,
        commands: true,
        files: true,
    };
    /// Reads `history, words, commands, files`. An empty list turns suggestions off.
    pub fn parse(list: &str) -> Self {
        let has = |name: &str| list.split(',').any(|s| s.trim().eq_ignore_ascii_case(name));
        Sources {
            history: has("history"),
            words: has("words"),
            commands: has("commands"),
            files: has("files"),
        }
    }
}

/// The best full line starting with `typed`: history, then words, then built-ins, then files.
pub fn suggest(
    typed: &str,
    from: Sources,
    history: &History,
    words: &[Word],
    files: impl FnOnce(&str) -> Option<String>,
) -> Option<String> {
    if typed.trim().is_empty() || typed.starts_with('=') {
        return None;
    }
    // A complete name must run as typed: `cal` should not turn into `calc`.
    let lower = typed.to_lowercase();
    let exact = |s: &str| s.to_lowercase() == lower;
    if words.iter().flat_map(Word::aliases).any(exact) || BUILTINS.iter().any(|b| exact(b.0)) {
        return None;
    }
    let longer = |s: &&str| s.len() > typed.len() && starts_with_ci(s, typed);
    let found = from
        .history
        .then(|| history.succeeded_newest_first().find(longer))
        .flatten()
        // The first fit in `names`, found without sorting: this runs for every typed letter.
        .or_else(|| {
            visible(words)
                .filter(longer)
                .min_by_key(|s| s.to_lowercase())
                .filter(|_| from.words)
        })
        .or_else(|| {
            BUILTINS
                .iter()
                .map(|b| b.0)
                .find(longer)
                .filter(|_| from.commands)
        })
        .map(str::to_owned)
        .or_else(|| if from.files { files(typed) } else { None })?;
    // Keep what was typed, in the case it was typed.
    let tail: String = found.chars().skip(typed.chars().count()).collect();
    (!tail.is_empty()).then(|| format!("{typed}{tail}"))
}

/// Everything matching `text`, for the pop-up list.
pub fn matches<'a>(
    text: &str,
    anywhere: bool,
    history: &'a History,
    words: &'a [Word],
) -> Vec<&'a str> {
    let needle = text.to_lowercase();
    let (mut out, mut seen) = (Vec::new(), HashSet::new());
    for s in history.newest_first().chain(names(words)) {
        let hit = if anywhere {
            s.to_lowercase().contains(&needle)
        } else {
            starts_with_ci(s, text)
        };
        if hit && seen.insert(s) {
            out.push(s)
        }
    }
    out
}

/// Where a drive path being typed begins, also when it follows a word: `np c:\\win`.
pub fn path_start(typed: &str) -> Option<usize> {
    let b = typed.as_bytes();
    (0..b.len().saturating_sub(3)).rev().find(|&i| {
        b[i].is_ascii_alphabetic()
            && &b[i + 1..i + 3] == b":\\"
            && (i == 0 || matches!(b[i - 1], b' ' | b'"'))
    })
}

fn is_stop(c: char) -> bool {
    matches!(c, '\\' | '/' | ' ')
}

/// Character position just after the next delimiter, or the end.
pub fn next_stop(text: &str, from: usize) -> usize {
    let n = text.chars().count();
    text.chars()
        .enumerate()
        .skip(from)
        .find(|(_, c)| is_stop(*c))
        .map_or(n, |(i, _)| i + 1)
}
/// Character position just after the previous delimiter, or the start.
pub fn prev_stop(text: &str, from: usize) -> usize {
    let v: Vec<char> = text.chars().take(from.saturating_sub(1)).collect();
    v.iter().rposition(|c| is_stop(*c)).map_or(0, |i| i + 1)
}

/// Delete the selection, or back to the previous stop when nothing is selected.
pub fn delete_prev_stop(text: &str, from: usize, to: usize) -> (String, usize) {
    let cut = if from != to {
        from
    } else {
        prev_stop(text, from)
    };
    let out: String = text
        .chars()
        .enumerate()
        .filter(|&(i, _)| i < cut || i >= to)
        .map(|(_, c)| c)
        .collect();
    (out, cut)
}

/// Swap the last two terms.
pub fn transpose(text: &str) -> String {
    let mut v: Vec<&str> = text.split_whitespace().collect();
    let n = v.len();
    if n < 2 {
        return text.to_owned();
    }
    v.swap(n - 1, n - 2);
    v.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::parse;
    fn lib() -> Vec<Word> {
        parse("[_startup]\nFilename=a\n[docs/api,help2]\nFilename=b\n[Jotter]\nFilename=c")
    }
    #[test]
    fn order_and_case() {
        let h = History::load("docs/zeta\n");
        let s = |t: &str| suggest(t, Sources::ALL, &h, &lib(), |_| None);
        assert_eq!(s("DO").as_deref(), Some("DOcs/zeta"));
        assert_eq!(s("docs/a").as_deref(), Some("docs/api"));
        assert_eq!(s("jo").as_deref(), Some("jotter"));
        assert_eq!(s("qu").as_deref(), Some("quit"));
        assert_eq!(s("_s"), None);
        assert_eq!(s("=1"), None);
        assert_eq!(s("jotter"), None);
        assert_eq!(
            suggest(r"c:\w", Sources::ALL, &h, &[], |_| Some(
                r"C:\Windows".into()
            ))
            .as_deref(),
            Some(r"c:\windows")
        );
    }
    #[test]
    fn failed_history_lines_are_not_suggested() {
        let mut h = History::load("docs/zeta\n");
        h.fail("docs/zeta");
        assert_eq!(
            suggest("do", Sources::ALL, &h, &lib(), |_| None).as_deref(),
            Some("docs/api")
        );
    }
    #[test]
    fn complete_names_are_left_alone() {
        let w = parse("[cal]\nFilename=a\n[calc]\nFilename=b");
        let h = History::load("cal 2027\njot x\n");
        let s = |t: &str| suggest(t, Sources::ALL, &h, &w, |_| None);
        assert_eq!(s("cal"), None);
        assert_eq!(s("Jot"), None);
        assert_eq!(s("cal ").as_deref(), Some("cal 2027"));
    }
    #[test]
    fn paths_after_words() {
        assert_eq!(path_start(r"c:\w"), Some(0));
        assert_eq!(path_start(r"np c:\a b\w"), Some(3));
        assert_eq!(path_start(r#"copy c:\a "d:\é"#), Some(11));
        for no in ["", "c:\\", "abc:\\x", "http://x", "é"] {
            assert_eq!(path_start(no), None, "{no}")
        }
    }
    #[test]
    fn sources_can_be_turned_off() {
        let (h, w) = (History::load("jot down\n"), parse("[jolly]\nFilename=a"));
        let s = |list: &str| {
            suggest("jo", Sources::parse(list), &h, &w, |_| {
                Some("joined".into())
            })
        };
        assert_eq!(
            s("history, words, commands, files").as_deref(),
            Some("jot down")
        );
        assert_eq!(s("Words,files").as_deref(), Some("jolly"));
        assert_eq!(s("commands").as_deref(), Some("jot"));
        assert_eq!(s("files").as_deref(), Some("joined"));
        assert_eq!(s(""), None);
        assert_eq!(Sources::parse("history,words,commands,files"), Sources::ALL);
    }
    #[test]
    fn lists() {
        let h = History::load("my docs\n");
        assert_eq!(matches("docs", false, &h, &lib()), ["docs/api"]);
        assert_eq!(matches("docs", true, &h, &lib()), ["my docs", "docs/api"]);
    }
    #[test]
    fn names_are_sorted_and_skip_hooks() {
        assert_eq!(names(&lib()), ["docs/api", "help2", "Jotter"]);
    }
    #[test]
    fn suggests_the_first_name_in_order() {
        // Names that differ only in case keep the order of the file.
        let w = parse("[zeta,_zed,ALPHA]\nFilename=a\n[Alpha,alphabet]\nFilename=b\n[ΟΔΟΣ,Οδος]\nFilename=c\n[zebra]\nFilename=d");
        let s = |t: &str| suggest(t, Sources::ALL, &History::default(), &w, |_| None);
        assert_eq!(
            names(&w),
            ["ALPHA", "Alpha", "alphabet", "zebra", "zeta", "ΟΔΟΣ", "Οδος"]
        );
        assert_eq!(s("al").as_deref(), Some("alPHA"));
        assert_eq!(s("z").as_deref(), Some("zebra"));
        assert_eq!(s("οδ").as_deref(), Some("οδΟΣ"));
        assert_eq!(s("οδος"), None);
    }
    #[test]
    fn matches_are_listed_once() {
        let (h, w) = (
            History::load("jot x\nJolly\n"),
            parse("[jolly,Jolly]\nFilename=a\n[jolly]\nFilename=b"),
        );
        assert_eq!(names(&w), ["jolly", "Jolly", "jolly"]);
        for anywhere in [false, true] {
            assert_eq!(matches("jo", anywhere, &h, &w), ["Jolly", "jot x", "jolly"])
        }
    }
    #[test]
    fn stops() {
        assert_eq!(next_stop("docs/api x", 0), 5);
        assert_eq!(next_stop("docs/api x", 5), 9);
        assert_eq!(next_stop("docs/api x", 9), 10);
        assert_eq!(prev_stop("docs/api x", 10), 9);
        assert_eq!(prev_stop("docs/api x", 9), 5);
        assert_eq!(prev_stop("docs/api x", 5), 0);
        assert_eq!(prev_stop("", 0), 0);
        assert_eq!(
            delete_prev_stop("docs/api x", 10, 10),
            ("docs/api ".into(), 9)
        );
        assert_eq!(delete_prev_stop("docs/api ", 9, 9), ("docs/".into(), 5));
        assert_eq!(delete_prev_stop("docs/", 5, 5), ("".into(), 0));
        assert_eq!(delete_prev_stop("docs/api x", 5, 8), ("docs/ x".into(), 5));
        assert_eq!(transpose("copy a b"), "copy b a");
        assert_eq!(transpose("one"), "one");
    }
}
