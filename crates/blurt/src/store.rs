//! The files SlickClock keeps, all in one folder: `settings.json`, `words.json`, `notes.txt` and `history.txt`.
//!
//! Several threads change them, so every change reads, changes and writes under one lock. A file that cannot be
//! read or understood is an error and is never overwritten.
use crate::{config::{pairs, Config}, words::{self, Word}};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{fs, io, path::{Path, PathBuf}, sync::Mutex, time::SystemTime};

/// Goes up when an older SlickClock could no longer read the files correctly.
const VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    version: u32,
    /// Whether the taskbar clock is on.
    pub clock: bool,
    pub command_bar: bool,
    pub options: Config,
    /// Where the bar was last. None until it has been somewhere.
    pub place: Option<Place>,
    /// The same of the notes window.
    pub notes_window: Option<Frame>,
    /// Whether the welcome guide is done. Files from before there was one do not say, and need none.
    #[serde(default = "yes")]
    pub welcomed: bool,
}
fn yes() -> bool { true }
impl Default for Settings {
    fn default() -> Self { Self { version: VERSION, clock: true, command_bar: true, options: Config::default(), place: None, notes_window: None, welcomed: false } }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place { pub x: i32, pub y: i32, pub width: i32 }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frame { pub x: i32, pub y: i32, pub width: i32, pub height: i32, pub maximized: bool }

#[derive(Serialize, Deserialize)]
struct WordFile { version: u32, words: Vec<Word> }

/// Only the number, which is looked at before the rest.
#[derive(Deserialize)]
struct Version { version: u32 }

pub struct Store { dir: PathBuf }

static LOCK: Mutex<()> = Mutex::new(());
fn locked<R>(f: impl FnOnce() -> R) -> R {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    f()
}

impl Store {
    pub fn new(dir: PathBuf) -> Self { Self { dir } }
    pub fn dir(&self) -> &Path { &self.dir }
    fn file(&self, name: &str) -> PathBuf { self.dir.join(name) }
    fn settings_file(&self) -> PathBuf { self.file("settings.json") }
    fn words_file(&self) -> PathBuf { self.file("words.json") }

    fn save(&self, path: &Path, text: &str) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        write(path, text)
    }

    /// The settings, or the usual ones if there is no file yet.
    pub fn settings(&self) -> io::Result<Settings> {
        let mut s: Settings = load(&self.settings_file())?.unwrap_or_default();
        s.options.tidy();
        Ok(s)
    }
    pub fn change_settings(&self, f: impl FnOnce(&mut Settings)) -> io::Result<()> {
        locked(|| {
            let old = self.settings()?;
            let mut new = old.clone();
            f(&mut new);
            if new == old && self.settings_file().exists() { return Ok(()) }
            self.save(&self.settings_file(), &json(&new)?)
        })
    }

    /// The words, or the first ones if there is no file yet.
    pub fn words(&self) -> io::Result<Vec<Word>> {
        Ok(load::<WordFile>(&self.words_file())?.map_or_else(|| words::parse(words::STARTER), |f| f.words))
    }
    /// When the words were last written. None if they never were.
    pub fn words_stamp(&self) -> Option<SystemTime> { fs::metadata(self.words_file()).and_then(|m| m.modified()).ok() }
    /// Change the words, and give back the new list. With `keep`, the old ones go to a word pack that can be
    /// imported again.
    pub fn change_words(&self, keep: bool, f: impl FnOnce(Vec<Word>) -> io::Result<Vec<Word>>) -> io::Result<Vec<Word>> {
        locked(|| {
            let old = self.words()?;
            let pack = (keep && self.words_file().exists()).then(|| words::serialize(&old));
            let new = f(old)?;
            if let Some(pack) = pack { self.save(&self.file("words-backup.qrs"), &pack)? }
            self.save_words(&new)?;
            Ok(new)
        })
    }
    fn save_words(&self, list: &[Word]) -> io::Result<()> {
        self.save(&self.words_file(), &json(&WordFile { version: VERSION, words: list.to_vec() })?)
    }

    pub fn notes(&self) -> io::Result<String> { Ok(read(&self.file("notes.txt"))?.unwrap_or_default()) }
    pub fn save_notes(&self, text: &str) -> io::Result<()> { self.save(&self.file("notes.txt"), text) }
    pub fn history(&self) -> io::Result<String> { Ok(read(&self.file("history.txt"))?.unwrap_or_default()) }
    pub fn save_history(&self, text: &str) -> io::Result<()> { self.save(&self.file("history.txt"), text) }

    /// Before version 0.3 the bar kept its files in `blurt`, and SlickClock its switches in `slickclock.ini`. Copy
    /// what is there and leave the old files alone. This happens once: `settings.json` is written last and
    /// says that it is done.
    pub fn bring_over(&self, blurt: &Path) -> io::Result<()> {
        locked(|| {
            if self.settings_file().try_exists()? { return Ok(()) }
            let old = |path: PathBuf| read(&path).map_err(|e| about(&path, e));
            let before = ["words.qrs", "jot.txt", "history.txt", "blurt.ini", "place.ini"].map(|name| blurt.join(name));
            let ours = ["words.json", "notes.txt", "history.txt", "slickclock.ini"].map(|name| self.file(name));
            let mut new = true;
            for path in before.iter().chain(&ours) { new &= !path.try_exists()? }
            if !self.words_file().try_exists()? {
                if let Some(t) = old(blurt.join("words.qrs"))? { self.save_words(&words::parse(&t))? }
            }
            for (from, to) in [("jot.txt", "notes.txt"), ("history.txt", "history.txt")] {
                if self.file(to).try_exists()? { continue }
                if let Some(t) = old(blurt.join(from))? { self.save(&self.file(to), &t)? }
            }
            let mut s = Settings::default();
            // Someone new gets the two main things. The clock already shows the time, and notes can wait.
            if new { (s.options.auto_hide, s.options.jot) = (true, false) }
            if let Some(t) = old(blurt.join("blurt.ini"))? { s.options = Config::parse(&t) }
            if let Some(t) = old(blurt.join("place.ini"))? {
                let get = |key: &str| pairs(&t).find(|p| p.0 == key).and_then(|p| p.1.parse().ok());
                if let (Some(x), Some(y), Some(width)) = (get("x"), get("y"), get("width")) { s.place = Some(Place { x, y, width }) }
            }
            if let Some(t) = old(self.file("slickclock.ini"))? {
                for (key, value) in pairs(&t) {
                    let on = !value.eq_ignore_ascii_case("off");
                    match key { "clock" => s.clock = on, "command_bar" => s.command_bar = on, _ => {} }
                }
            }
            self.save(&self.settings_file(), &json(&s)?)
        })
    }
}

fn about(path: &Path, e: io::Error) -> io::Error { io::Error::new(e.kind(), format!("{}: {e}", path.display())) }

fn json(value: &impl Serialize) -> io::Result<String> { Ok(serde_json::to_string_pretty(value)? + "\n") }

/// None if the file does not exist.
fn load<T: DeserializeOwned>(path: &Path) -> io::Result<Option<T>> {
    let wrong = |e: serde_json::Error| about(path, e.into());
    let Some(text) = read(path).map_err(|e| about(path, e))? else { return Ok(None) };
    let Version { version } = serde_json::from_str(&text).map_err(wrong)?;
    if version > VERSION { return Err(about(path, io::Error::other("A newer version of SlickClock wrote this file."))) }
    serde_json::from_str(&text).map(Some).map_err(wrong)
}

/// None if the file does not exist. Other errors matter: we must not overwrite a file we failed to read.
pub fn read(path: &Path) -> io::Result<Option<String>> {
    match fs::read(path) {
        Ok(b) => Ok(Some(words::decode(&b))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
/// Write beside the file, then swap it in, so a crash cannot leave half a file.
pub fn write(path: &Path, s: &str) -> io::Result<()> {
    use io::Write;
    let tmp = path.with_extension("tmp");
    let mut f = fs::File::create(&tmp)?;
    f.write_all(s.as_bytes())?;
    f.sync_all()?;
    drop(f);
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder that is gone after the test.
    struct Temp(PathBuf);
    impl Temp {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("slickclock-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(dir.join("blurt")).unwrap();
            Self(dir)
        }
        fn blurt(&self) -> PathBuf { self.0.join("blurt") }
        fn store(&self) -> Store { Store::new(self.0.join("new")) }
    }
    impl Drop for Temp {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }

    #[test]
    fn everything_comes_back_as_it_was_saved() {
        let t = Temp::new("round");
        let s = t.store();
        assert_eq!(s.settings().unwrap(), Settings::default());
        assert_eq!(s.words().unwrap().len(), 6);
        s.change_settings(|s| {
            s.clock = false;
            s.options.accent = 0x00FF0A;
            s.options.suggest.files = false;
            s.place = Some(Place { x: -5, y: 7, width: 420 });
            s.notes_window = Some(Frame { x: 1, y: 2, width: 3, height: 4, maximized: true });
        }).unwrap();
        let now = s.settings().unwrap();
        assert!(!now.clock && now.command_bar && now.options.accent == 0xFF0A && !now.options.suggest.files);
        assert_eq!(now.place, Some(Place { x: -5, y: 7, width: 420 }));
        assert_eq!(now.notes_window, Some(Frame { x: 1, y: 2, width: 3, height: 4, maximized: true }));
        assert!(read(&s.settings_file()).unwrap().unwrap().contains("\"#00FF0A\""));
        let w = Word {
            name: "a,b".into(), target: r"C:\é".into(), params: "\"1\"\n2".into(), show: words::Show::Maximized, admin: true,
            extra: vec![("GUID".into(), "{1}".into())], ..Default::default()
        };
        s.change_words(true, |_| Ok(vec![w.clone()])).unwrap();
        assert_eq!(s.words().unwrap(), [w]);
        // There was no file to keep a copy of.
        assert!(!s.file("words-backup.qrs").exists());
        s.change_words(true, |_| Ok(vec![])).unwrap();
        assert_eq!(s.words().unwrap(), []);
        assert_eq!(words::parse(&read(&s.file("words-backup.qrs")).unwrap().unwrap())[0].name, "a,b");
        assert_eq!(s.notes().unwrap(), "");
        s.save_notes("hi").unwrap();
        assert_eq!(s.notes().unwrap(), "hi");
    }

    #[test]
    fn a_file_that_makes_no_sense_is_not_overwritten() {
        let t = Temp::new("broken");
        let s = t.store();
        fs::create_dir_all(s.dir()).unwrap();
        for bad in ["", "{\"version\":1,", "{\"version\":2}", "{\"version\":1,\"clock\":3,\"words\":3}"] {
            fs::write(s.settings_file(), bad).unwrap();
            fs::write(s.words_file(), bad).unwrap();
            assert!(s.change_settings(|s| s.clock = false).unwrap_err().to_string().contains("settings.json"), "{bad}");
            assert!(s.change_words(true, |_| Ok(vec![])).unwrap_err().to_string().contains("words.json"), "{bad}");
            assert_eq!(fs::read_to_string(s.settings_file()).unwrap(), bad);
            assert_eq!(fs::read_to_string(s.words_file()).unwrap(), bad);
        }
        // An option from a later version is no reason to stop, and a missing one has its usual value.
        fs::write(s.settings_file(), r#"{"version":1,"new":[1],"options":{"font_size":900,"later":1}}"#).unwrap();
        let o = s.settings().unwrap().options;
        assert_eq!((o.font_size, o.hotkey.as_str()), (72, "Win+Q"));
        // Whoever has used SlickClock before the guide existed does not get it.
        assert!(s.settings().unwrap().welcomed);
    }

    #[test]
    fn old_files_are_copied_once_and_stay() {
        let t = Temp::new("old");
        let (s, blurt) = (t.store(), t.blurt());
        let files = [
            ("blurt.ini", "\u{feff}; mine\r\nhotkey=Alt+K\r\njot=0\r\n"), ("words.qrs", "[np]\r\nFilename=\"notepad.exe\"\r\nGUID={1}\r\n"),
            ("jot.txt", "a\r\nb"), ("history.txt", "np\r\n"), ("place.ini", "x=1\r\ny=2\r\nwidth=300\r\n"),
        ];
        for (name, text) in files { fs::write(blurt.join(name), text).unwrap() }
        fs::create_dir_all(s.dir()).unwrap();
        fs::write(s.file("slickclock.ini"), "clock = OFF\r\ncommand_bar=on\r\n").unwrap();

        s.bring_over(&blurt).unwrap();
        let now = s.settings().unwrap();
        assert!(!now.clock && now.command_bar && !now.options.jot && !now.options.auto_hide && !now.welcomed);
        assert_eq!((now.options.hotkey.as_str(), now.options.jot_hotkey.as_str()), ("Alt+K", "Win+J"));
        assert_eq!(now.place, Some(Place { x: 1, y: 2, width: 300 }));
        assert_eq!(s.words().unwrap(), words::parse(files[1].1));
        assert_eq!((s.notes().unwrap().as_str(), s.history().unwrap().as_str()), ("a\r\nb", "np\r\n"));
        for (name, text) in files { assert_eq!(fs::read_to_string(blurt.join(name)).unwrap(), text) }

        // Later changes on either side stay where they are.
        fs::write(blurt.join("jot.txt"), "old").unwrap();
        s.save_notes("new").unwrap();
        s.bring_over(&blurt).unwrap();
        assert_eq!(s.notes().unwrap(), "new");
    }

    #[test]
    fn a_copy_that_failed_goes_on_at_the_next_start() {
        let t = Temp::new("again");
        let (s, blurt) = (t.store(), t.blurt());
        fs::write(blurt.join("words.qrs"), "[np]\nFilename=n").unwrap();
        // A folder with that name cannot be read as a file.
        fs::create_dir(blurt.join("jot.txt")).unwrap();
        assert!(s.bring_over(&blurt).unwrap_err().to_string().contains("jot.txt"));
        assert!(!s.settings_file().exists());
        fs::remove_dir(blurt.join("jot.txt")).unwrap();
        fs::write(blurt.join("jot.txt"), "notes").unwrap();
        s.bring_over(&blurt).unwrap();
        assert_eq!((s.notes().unwrap().as_str(), s.words().unwrap().len()), ("notes", 1));
        assert!(s.settings().unwrap().options.jot);
    }

    #[test]
    fn a_first_start_has_nothing_to_copy() {
        let t = Temp::new("first");
        let s = t.store();
        s.bring_over(&t.blurt()).unwrap();
        let mut new = Settings::default();
        (new.options.auto_hide, new.options.jot) = (true, false);
        assert_eq!(s.settings().unwrap(), new);
        assert!(!new.welcomed && s.settings_file().exists() && s.words_stamp().is_none());
        assert_eq!(s.words().unwrap().len(), 6);
    }
}
