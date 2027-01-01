//! Turns a typed line into things to do. Nothing here touches the system.
use crate::{
    math,
    words::{Show, Word},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Builtin {
    Add,
    Corner,
    Export,
    Help,
    Hide,
    Import,
    Notes,
    Quit,
    SavePos,
    Setup,
}

pub const BUILTINS: [(&str, Builtin); 10] = [
    ("add", Builtin::Add),
    ("corner", Builtin::Corner),
    ("export", Builtin::Export),
    ("help", Builtin::Help),
    ("hide", Builtin::Hide),
    ("import", Builtin::Import),
    ("jot", Builtin::Notes),
    ("quit", Builtin::Quit),
    ("savepos", Builtin::SavePos),
    ("setup", Builtin::Setup),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    Shutdown,
    Standby,
    Hibernate,
    ScreenSave,
}

/// Who to run a command as, when overriding the word's own choice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RunAs {
    #[default]
    Normal,
    Admin,
    OtherUser,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Leave this text in the bar.
    Answer(String),
    Builtin(Builtin),
    /// A new word, with this name if one was typed after `add`.
    Add(String),
    /// Turn auto-hide on (`hide auto`) or off (`hide off`).
    AutoHide(bool),
    /// If `typed` is set, the line matched no word: when opening fails, try `Engine::fallback` with it.
    /// `word` is the word that asked for this, if one did.
    Open {
        target: String,
        params: String,
        dir: String,
        show: Show,
        admin: bool,
        other_user: bool,
        typed: Option<String>,
        word: Option<Box<Word>>,
    },
    Copy(String),
    CopyFile(String),
    System(System),
    SetPos(i32, i32, Option<i32>),
    Calendar,
    ClockSettings,
    /// Ask for input, then call `Engine::word` with it.
    Ask(Box<Word>, RunAs),
    Fail(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub wait: u32,
    pub action: Action,
}

pub trait Host {
    fn var(&self, name: &str) -> Option<String>;
    fn clipboard(&self) -> String;
    fn exe_dir(&self) -> String;
}

pub struct Engine<'a> {
    pub words: &'a [Word],
    pub web_extensions: &'a [String],
    pub host: &'a dyn Host,
    pub clock_settings: bool,
}

const MAX_DEPTH: u32 = 8;
const MAX_STEPS: usize = 200;
const LOOPS: &str = "@multi@ words call each other in a loop";
const TOO_MUCH: &str = "That @multi@ word does too much";

/// It is only the message that @multi@ gave up.
fn stuck(steps: &[Step]) -> bool {
    matches!(steps, [Step { action: Action::Fail(why), .. }] if why == LOOPS || why == TOO_MUCH)
}

impl Engine<'_> {
    pub fn run(&self, line: &str, run_as: RunAs) -> Vec<Step> {
        self.line(line, run_as, 0)
    }

    /// Run every word with this name. None if there is none.
    pub fn named(&self, name: &str, args: &str) -> Option<Vec<Step>> {
        self.named_at(name, args, RunAs::Normal, 0)
    }

    pub fn word(&self, w: &Word, args: &str, run_as: RunAs) -> Vec<Step> {
        self.word_at(w, args, run_as, 0)
    }

    /// What to do with a line that could not be opened.
    pub fn fallback(&self, line: &str) -> Vec<Step> {
        self.named("_default", line)
            .unwrap_or_else(|| now(Action::Fail(format!("Nothing here is called \"{line}\""))))
    }

    fn named_at(&self, name: &str, args: &str, run_as: RunAs, depth: u32) -> Option<Vec<Step>> {
        let hits: Vec<&Word> = self.words.iter().filter(|w| w.answers_to(name)).collect();
        if hits.is_empty() {
            return None;
        }
        let mut out = Vec::new();
        for w in hits {
            let steps = self.word_at(w, args, run_as, depth);
            // Inside @multi@, one that loops stops it all, as there. What was typed runs the others with that name.
            if depth > 0 && stuck(&steps) {
                return Some(steps);
            }
            out.extend(steps);
        }
        Some(out)
    }

    fn line(&self, line: &str, run_as: RunAs, depth: u32) -> Vec<Step> {
        let line = line.trim();
        if line.is_empty() {
            return vec![];
        }
        if let Some(sum) = line.strip_prefix('=') {
            return now(match math::eval(sum) {
                Ok(v) => Action::Answer(format!("={v}")),
                Err(e) => Action::Fail(e),
            });
        }
        if let Some((_, b)) = BUILTINS.iter().find(|(n, _)| line.eq_ignore_ascii_case(n)) {
            return now(Action::Builtin(*b));
        }
        let (name, args) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        if name.eq_ignore_ascii_case("add") {
            return now(Action::Add(args.trim().to_owned()));
        }
        if name.eq_ignore_ascii_case("hide") {
            match args.trim().to_lowercase().as_str() {
                "auto" => return now(Action::AutoHide(true)),
                "off" => return now(Action::AutoHide(false)),
                _ => {}
            }
        }
        if let Some(steps) = self.named_at(name, args.trim(), run_as, depth) {
            return steps;
        }
        if self.clock_settings && line.eq_ignore_ascii_case("clocksettings") {
            return now(Action::ClockSettings);
        }
        // `?black cats` runs the word `?` with `black cats`, when nothing is called `?black`.
        if let Some((mark, rest)) = punctuation_word(line) {
            if let Some(steps) = self.named_at(mark, rest.trim(), run_as, depth) {
                return steps;
            }
        }

        let open = |target: String, params: String| {
            now(Action::Open {
                target,
                params,
                dir: String::new(),
                show: Show::Normal,
                admin: run_as == RunAs::Admin,
                other_user: run_as == RunAs::OtherUser,
                typed: Some(line.to_owned()),
                word: None,
            })
        };
        if let Some(url) = self.as_url(line) {
            return open(url, String::new());
        }
        let expanded = self.fill(line, None, false);
        let (target, params) = split_command(&expanded);
        open(target, params)
    }

    fn as_url(&self, line: &str) -> Option<String> {
        if line.contains(char::is_whitespace) {
            return None;
        }
        if is_url(line) {
            return Some(line.to_owned());
        }
        let host = line.split(['/', '?', '#', ':']).next()?.to_lowercase();
        let named = self
            .web_extensions
            .iter()
            .any(|e| host.len() > e.len() && host.ends_with(e.as_str()));
        (!line.contains('\\') && (named || (host.starts_with("www.") && host.len() > 4)))
            .then(|| format!("https://{line}"))
    }

    fn word_at(&self, w: &Word, args: &str, run_as: RunAs, depth: u32) -> Vec<Step> {
        let (admin, other_user) = match run_as {
            RunAs::Admin => (true, false),
            RunAs::OtherUser => (false, true),
            RunAs::Normal => (w.admin, !w.admin && w.other_user),
        };
        let effective = if admin {
            RunAs::Admin
        } else if other_user {
            RunAs::OtherUser
        } else {
            RunAs::Normal
        };
        if args.is_empty() && w.wants_input() {
            return now(Action::Ask(Box::new(w.clone()), effective));
        }
        let macro_name = w.target.trim().to_lowercase();
        let fill = |s: &str, url: bool| self.fill(s, Some(args), url);
        let takes_args = !args.is_empty() && !w.wants_input();
        let params = || {
            let p = fill(&w.params, false);
            match (takes_args, p.is_empty()) {
                (false, _) => p,
                (true, true) => args.to_owned(),
                _ => format!("{p} {args}"),
            }
        };
        now(match macro_name.as_str() {
            "@multi@" => return self.multi(&fill(&w.params, false), effective, depth),
            "@copy@" => match w.params.trim().strip_prefix("file:") {
                Some(f) => Action::CopyFile(fill(f, false)),
                None => Action::Copy(params()),
            },
            "@calendar@" => Action::Calendar,
            "@shutdown@" => Action::System(System::Shutdown),
            "@standby@" => Action::System(System::Standby),
            "@hibernate@" => Action::System(System::Hibernate),
            "@screensave@" => Action::System(System::ScreenSave),
            "@setpos@" => {
                let v: Vec<Option<i32>> =
                    w.params.split(',').map(|s| s.trim().parse().ok()).collect();
                match v[..] {
                    [Some(x), Some(y)] => Action::SetPos(x, y, None),
                    [Some(x), Some(y), Some(width)] => Action::SetPos(x, y, Some(width)),
                    _ => Action::Fail("@setpos@ needs x,y or x,y,width".into()),
                }
            }
            _ => {
                let url = is_url(&w.target);
                Action::Open {
                    target: fill(&w.target, url),
                    // A web page has nowhere to put stray arguments.
                    params: if url { fill(&w.params, true) } else { params() },
                    dir: fill(&w.dir, false),
                    show: w.show,
                    admin,
                    other_user,
                    typed: None,
                    word: Some(Box::new(w.clone())),
                }
            }
        })
    }

    /// `a@b@@c`: one `@` separates, and each extra one waits a second.
    fn multi(&self, list: &str, run_as: RunAs, depth: u32) -> Vec<Step> {
        if depth >= MAX_DEPTH {
            return now(Action::Fail(LOOPS.into()));
        }
        let (mut out, mut wait, mut first) = (Vec::new(), 0, true);
        for part in list.split('@') {
            if part.trim().is_empty() {
                wait += 1;
                continue;
            }
            let mut steps = self.line(part, run_as, depth + 1);
            // Not the other parts too: each of them could loop again, which takes seconds.
            if stuck(&steps) {
                return steps;
            }
            if let Some(s) = steps.first_mut() {
                s.wait += if first { 0 } else { wait }
            }
            out.extend(steps);
            if out.len() > MAX_STEPS {
                return now(Action::Fail(TOO_MUCH.into()));
            }
            (wait, first) = (0, false);
        }
        if out.is_empty() {
            return now(Action::Fail(
                "@multi@ needs a list of words in Parameters".into(),
            ));
        }
        out
    }

    /// Replace variables in one pass, so that text coming from the user or clipboard is never expanded again.
    fn fill(&self, template: &str, args: Option<&str>, url: bool) -> String {
        let mut out = String::new();
        let mut rest = template;
        while let Some(i) = rest.find(['$', '%']) {
            out += &rest[..i];
            rest = &rest[i..];
            let mark = &rest[..1];
            let hit = rest[1..].find(mark).and_then(|n| {
                let key = &rest[1..n + 1];
                let value = if mark == "%" {
                    self.host.var(key)
                } else {
                    match (key.to_ascii_uppercase().as_str(), args) {
                        ("W", Some(a)) => Some(encode(a)),
                        ("I", Some(a)) => Some(a.to_owned()),
                        ("C", _) => {
                            Some(self.host.clipboard()).map(|c| if url { encode(&c) } else { c })
                        }
                        ("D", _) => Some(self.host.exe_dir().chars().take(2).collect()),
                        ("SRPATH", _) => Some(self.host.exe_dir()),
                        _ => None,
                    }
                };
                value.map(|v| (v, n + 2))
            });
            match hit {
                Some((v, used)) => {
                    out += &v;
                    rest = &rest[used..]
                }
                None => {
                    out += mark;
                    rest = &rest[1..]
                }
            }
        }
        out + rest
    }

    pub fn expand_vars(&self, s: &str) -> String {
        self.fill(s, None, false)
    }
}

fn now(action: Action) -> Vec<Step> {
    vec![Step { wait: 0, action }]
}

/// A leading punctuation mark and the rest of the line, if that mark may name a word.
fn punctuation_word(line: &str) -> Option<(&str, &str)> {
    let mut chars = line.chars();
    let c = chars.next()?;
    if c.is_alphanumeric()
        || c.is_whitespace()
        || matches!(c, '=' | '\\' | '.' | '"' | '%' | '$' | '~')
    {
        return None;
    }
    let n = c.len_utf8();
    let rest = &line[n..];
    (!rest.is_empty()).then_some((&line[..n], rest))
}

/// Whether this path leads to another computer. `drive` says so for a drive letter.
pub fn on_network(path: &str, drive: impl Fn(char) -> bool) -> bool {
    let mut c = path.trim_start_matches([' ', '"']).chars();
    match (c.next(), c.next()) {
        (Some('\\' | '/'), Some('\\' | '/')) => true,
        (Some(d), Some(':')) if d.is_ascii_alphabetic() => drive(d),
        _ => false,
    }
}

pub fn is_url(s: &str) -> bool {
    match s.split_once(':') {
        // One letter before the colon is a drive.
        Some((scheme, rest)) => {
            scheme.len() > 1
                && scheme
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
                && (rest.starts_with("//") || scheme.eq_ignore_ascii_case("mailto"))
        }
        None => false,
    }
}

/// A short name for a web address: `https://www.bbc.co.uk/news` gives `bbc`.
pub fn link_name(url: &str) -> String {
    let host = url
        .split_once("://")
        .map_or(url, |p| p.1)
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("");
    let host = host
        .rsplit('@')
        .next()
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("")
        .to_lowercase();
    let mut parts: Vec<&str> = host
        .split('.')
        .filter(|p| !p.is_empty() && *p != "www")
        .collect();
    if parts.iter().all(|p| p.parse::<u8>().is_ok()) {
        return host;
    }
    if parts.len() > 1 {
        parts.pop();
    }
    // The `co` in `co.uk`.
    if parts.len() > 1 && parts[parts.len() - 1].len() <= 3 {
        parts.pop();
    }
    parts.last().unwrap_or(&"").to_string()
}

/// Percent-encode everything except RFC 3986 unreserved characters.
pub fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Files as one line of text, each in quotes, so that a path with spaces stays one argument.
pub fn file_list(paths: &[String]) -> String {
    paths
        .iter()
        .map(|p| format!("\"{p}\""))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Program and arguments; the program may be in double quotes.
pub fn split_command(s: &str) -> (String, String) {
    let s = s.trim();
    let (a, b) = match s.strip_prefix('"').and_then(|r| r.split_once('"')) {
        Some(p) => p,
        None => s.split_once(char::is_whitespace).unwrap_or((s, "")),
    };
    (a.to_owned(), b.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::parse;
    struct Fake;
    impl Host for Fake {
        fn var(&self, n: &str) -> Option<String> {
            n.eq_ignore_ascii_case("temp").then(|| r"C:\T".into())
        }
        fn clipboard(&self) -> String {
            "a&b $W$".into()
        }
        fn exe_dir(&self) -> String {
            r"E:\tools".into()
        }
    }
    fn run(lib: &str, line: &str) -> Vec<Step> {
        Engine {
            words: &parse(lib),
            web_extensions: &[".com".into()],
            host: &Fake,
            clock_settings: false,
        }
        .run(line, RunAs::Normal)
    }
    /// target|params of each step
    fn opened(lib: &str, line: &str) -> Vec<String> {
        run(lib, line)
            .into_iter()
            .map(|s| match s.action {
                Action::Open { target, params, .. } => format!("{}:{target}|{params}", s.wait),
                a => format!("{a:?}"),
            })
            .collect()
    }
    #[test]
    fn web_words_encode_once() {
        let l = "[g]\nFilename=https://x/?q=$W$";
        assert_eq!(
            opened(l, "G rust & c++ 100%"),
            ["0:https://x/?q=rust%20%26%20c%2B%2B%20100%25|"]
        );
        assert!(matches!(run(l, "g")[0].action, Action::Ask(..)));
    }
    #[test]
    fn input_is_not_expanded_again() {
        let l = "[a]\nFilename=x.exe\nParams=$I$ $C$ %TEMP% %nope% 5% $D$ $SRPATH$";
        assert_eq!(
            opened(l, "a %TEMP% $C$"),
            [r"0:x.exe|%TEMP% $C$ a&b $W$ C:\T %nope% 5% E: E:\tools"]
        );
        assert_eq!(
            opened("[c]\nFilename=http://x/$C$", "c"),
            ["0:http://x/a%26b%20%24W%24|"]
        );
    }
    #[test]
    fn plain_arguments_are_appended() {
        assert_eq!(
            opened("[e]\nFilename=ed.exe\nParams=-n", "e my file"),
            ["0:ed.exe|-n my file"]
        );
        assert_eq!(opened("[e]\nFilename=ed.exe", "e f"), ["0:ed.exe|f"]);
    }
    #[test]
    fn same_name_runs_all() {
        assert_eq!(
            opened("[a]\nFilename=1\n[b,A]\nFilename=2", "a"),
            ["0:1|", "0:2|"]
        );
    }
    #[test]
    fn multi_waits() {
        let l = "[m]\nFilename=@MULTI@\nParams=c@c@@c@@@c x\n[c]\nFilename=c.exe";
        assert_eq!(
            opened(l, "m"),
            ["0:c.exe|", "0:c.exe|", "1:c.exe|", "2:c.exe|x"]
        );
    }
    #[test]
    fn multi_loops_stop() {
        let s = run("[m]\nFilename=@multi@\nParams=m", "m");
        assert!(matches!(
            &s[..],
            [Step {
                action: Action::Fail(_),
                ..
            }]
        ));
        assert!(run("[m]\nFilename=@multi@\nParams=m@m@m@m", "m").len() <= MAX_STEPS + 4);
        // Without a limit on all of it, these take minutes.
        let many = ["m"; 30].join("@");
        let fails = |s: &[Step]| {
            s.iter()
                .filter(|s| s.action == Action::Fail(LOOPS.into()))
                .count()
        };
        let s = run(&format!("[m]\nFilename=@multi@\nParams=x.exe@{many}"), "m");
        assert_eq!((s.len(), fails(&s)), (1, 1));
        // Words with the same name: the good one still runs when it is typed.
        let twice = format!("[m]\nFilename=@multi@\nParams={many}\n");
        let s = run(&format!("{twice}{twice}[m]\nFilename=good.exe\n"), "m");
        assert_eq!((s.len(), fails(&s)), (3, 2));
        assert!(matches!(&s[2].action, Action::Open { target, .. } if target == "good.exe"));
    }
    #[test]
    fn empty_multi_says_so() {
        for p in ["", "@@"] {
            assert!(matches!(
                run(&format!("[m]\nFilename=@multi@\nParams={p}"), "m")[0].action,
                Action::Fail(_)
            ));
        }
    }
    #[test]
    fn names_for_links() {
        for (url, name) in [
            ("https://www.bbc.co.uk/news", "bbc"),
            ("https://en.wikipedia.org/wiki/A.B", "wikipedia"),
            ("http://localhost:80/x", "localhost"),
            ("https://u:p@GitHub.com", "github"),
            ("http://10.0.0.1/", "10.0.0.1"),
            ("https://", ""),
        ] {
            assert_eq!(link_name(url), name, "{url}")
        }
    }
    #[test]
    fn the_command_line_keeps_its_quotes() {
        assert_eq!(
            split_command(r#""C:\a b\blurt.exe"  np "c d.txt""#).1,
            r#"np "c d.txt""#
        );
        assert_eq!(split_command(r"C:\blurt.exe").1, "");
    }
    #[test]
    fn copied_files_as_text() {
        assert_eq!(
            file_list(&[r"C:\a b\c.txt".into(), r"C:\d".into()]),
            r#""C:\a b\c.txt" "C:\d""#
        );
        assert_eq!(file_list(&[]), "");
    }
    #[test]
    fn only_words_are_named_as_the_cause() {
        let word = |lib: &str, line: &str| match run(lib, line).remove(0).action {
            Action::Open { word, .. } => word.map(|w| w.name),
            a => panic!("{a:?}"),
        };
        assert_eq!(word("[x]\nFilename=x.exe", "x"), Some("x".into()));
        assert_eq!(word("", "x.exe"), None);
        match run("[x]\nFilename=x.exe\nRunAsAny=-1", "x")
            .remove(0)
            .action
        {
            Action::Open {
                other_user, admin, ..
            } => assert!(other_user && !admin),
            a => panic!("{a:?}"),
        }
    }
    #[test]
    fn unknown_lines() {
        assert_eq!(opened("", "example.com/a"), ["0:https://example.com/a|"]);
        assert_eq!(opened("", "www.x.nl"), ["0:https://www.x.nl|"]);
        assert_eq!(opened("", "http://a.b"), ["0:http://a.b|"]);
        assert_eq!(opened("", r"C:\x.com"), [r"0:C:\x.com|"]);
        assert_eq!(
            opened("", r#""C:\a b\c.exe" -d "e f""#),
            [r#"0:C:\a b\c.exe|-d "e f""#]
        );
        assert_eq!(opened("", r"%temp%\x.txt"), [r"0:C:\T\x.txt|"]);
    }
    #[test]
    fn network_paths() {
        let far = |p: &str| on_network(p, |d| d.eq_ignore_ascii_case(&'s'));
        for p in [
            r"\\srv\share\x.exe",
            "//srv/share/x",
            r"S:\x.exe",
            "s:x",
            "S:",
            r#""S:\a b\c.exe" -d"#,
            r#""\\srv\a b""#,
        ] {
            assert!(far(p), "{p}")
        }
        for p in [
            "",
            "s",
            "notepad",
            r"C:\x.exe",
            r"\x",
            "/x",
            "https://s:80/",
            "sms:1",
            "mailto:s:x",
            r"x S:\y",
            "é:x",
            "1:x",
        ] {
            assert!(!far(p), "{p}")
        }
    }
    #[test]
    fn clock_settings_is_a_hosted_fallback_after_imported_words() {
        let words = parse("[shortcut,clocksettings]\nFilename=@copy@\nParams=custom");
        let engine = Engine {
            words: &[],
            web_extensions: &[],
            host: &Fake,
            clock_settings: true,
        };
        assert_eq!(
            engine.run("ClockSettings", RunAs::Normal),
            now(Action::ClockSettings)
        );
        assert_eq!(
            Engine {
                words: &words,
                ..engine
            }
            .run("clocksettings", RunAs::Normal),
            now(Action::Copy("custom".into()))
        );
        assert!(matches!(
            run("", "clocksettings")[0].action,
            Action::Open { .. }
        ));
    }

    #[test]
    fn fallback_uses_default_word() {
        let w = parse("[_DEFAULT]\nFilename=http://s/$W$");
        let e = Engine {
            words: &w,
            web_extensions: &[],
            host: &Fake,
            clock_settings: false,
        };
        assert!(
            matches!(&e.fallback("a b")[0].action, Action::Open { target, .. } if target == "http://s/a%20b")
        );
        let e = Engine { words: &[], ..e };
        assert!(matches!(e.fallback("a b")[0].action, Action::Fail(_)));
    }
    #[test]
    fn punctuation_words_take_the_rest_without_a_space() {
        let l = "[?]\nFilename=https://x/?q=$W$\n[?cats]\nFilename=other.exe";
        assert_eq!(
            opened("[?]\nFilename=https://x/?q=$W$", "?cats"),
            ["0:https://x/?q=cats|"]
        );
        assert_eq!(
            opened("[?]\nFilename=https://x/?q=$W$", "? cats"),
            ["0:https://x/?q=cats|"]
        );
        assert_eq!(opened(l, "?cats"), ["0:other.exe|"]);
        assert_eq!(
            opened("[?]\nFilename=https://x/?q=$W$", "?black cats"),
            ["0:https://x/?q=black%20cats|"]
        );
        assert_eq!(
            opened("[?]\nFilename=https://x/?q=$W$", "=2*3"),
            ["Answer(\"=6\")"]
        );
        assert_eq!(opened("[.]\nFilename=dot.exe", ".hidden"), ["0:.hidden|"]);
        assert_eq!(opened("[?]\nFilename=q.exe", r"C:\x"), [r"0:C:\x|"]);
        assert_eq!(opened("[?]\nFilename=q.exe", r"\foo"), [r"0:\foo|"]);
        assert_eq!(opened("[?]\nFilename=q.exe", "/foo"), ["0:/foo|"]);
        assert_eq!(
            opened("[/]\nFilename=https://x/?q=$W$", "/cats"),
            ["0:https://x/?q=cats|"]
        );
        assert_eq!(
            opened("[/]\nFilename=https://x/?q=$W$", "/ cats"),
            ["0:https://x/?q=cats|"]
        );
        assert_eq!(
            opened(
                "[/]\nFilename=slash.exe\n[/cats]\nFilename=other.exe",
                "/cats"
            ),
            ["0:other.exe|"]
        );
        assert_eq!(
            opened("[/]\nFilename=slash.exe", "/foo"),
            ["0:slash.exe|foo"]
        );
        assert_eq!(opened("", "/foo"), ["0:/foo|"]);
        assert_eq!(
            opened("[?]\nFilename=q.exe", "\"C:\\a b\""),
            [r#"0:C:\a b|"#]
        );
        assert_eq!(opened("[?]\nFilename=q.exe", "%temp%"), ["0:C:\\T|"]);
        assert_eq!(
            opened("[!]\nFilename=bang.exe\nParams=$I$", "!now"),
            ["0:bang.exe|now"]
        );
    }

    #[test]
    fn macros_and_builtins() {
        let act = |l: &str, t: &str| run(l, t).remove(0).action;
        assert_eq!(act("", "=2*3"), Action::Answer("=6".into()));
        assert_eq!(
            act("[jot]\nFilename=x", "JOT"),
            Action::Builtin(Builtin::Notes)
        );
        assert_eq!(act("", "add"), Action::Builtin(Builtin::Add));
        assert_eq!(act("", "ADD np"), Action::Add("np".into()));
        assert_eq!(act("", "add  np extra"), Action::Add("np extra".into()));
        assert_eq!(act("", "hide"), Action::Builtin(Builtin::Hide));
        assert_eq!(act("", "HIDE auto"), Action::AutoHide(true));
        assert_eq!(act("", "hide off"), Action::AutoHide(false));
        assert_eq!(
            act("[c]\nFilename=@Copy@\nParams=$I$", "c hi  there"),
            Action::Copy("hi  there".into())
        );
        assert_eq!(
            act("[c]\nFilename=@copy@\nParams=file:%temp%\\a.txt", "c"),
            Action::CopyFile(r"C:\T\a.txt".into())
        );
        assert_eq!(
            act("[p]\nFilename=@setpos@\nParams=-5, 10,300", "p"),
            Action::SetPos(-5, 10, Some(300))
        );
        assert!(matches!(
            act("[p]\nFilename=@setpos@\nParams=x", "p"),
            Action::Fail(_)
        ));
        assert!(run("", "   ").is_empty());
    }

    #[test]
    fn lowercase_macros_and_run_as_other_user() {
        let l = "[g]\nFilename=https://x/?q=$w$\n[a]\nFilename=x.exe\nParams=$i$ $c$ $d$ $srpath$";
        assert!(matches!(run(l, "g")[0].action, Action::Ask(..)));
        assert_eq!(opened(l, "g a b"), ["0:https://x/?q=a%20b|"]);
        assert_eq!(opened(l, "a hi"), [r"0:x.exe|hi a&b $W$ E: E:\tools"]);
        let w = parse("[a]\nFilename=x.exe");
        let e = Engine {
            words: &w,
            web_extensions: &[],
            host: &Fake,
            clock_settings: false,
        };
        assert!(matches!(
            e.run("a", RunAs::OtherUser)[0].action,
            Action::Open {
                admin: false,
                other_user: true,
                ..
            }
        ));
        assert!(matches!(
            e.run("cmd.exe", RunAs::OtherUser)[0].action,
            Action::Open {
                admin: false,
                other_user: true,
                ..
            }
        ));
    }
}
