//! Bounded local transition log.
//!
//! Plain text lines, one per state transition (never per repaint), written to the
//! app's own per-user folder. At most [`MAX_FILES`] files of [`MAX_FILE_BYTES`] each
//! are kept, so the log can never grow past about 3 MiB. Nothing is uploaded and
//! nothing is sent over a network.
//!
//! Logging is strictly best effort: every failure (no folder, disk full, a file held
//! open by a virus scanner) is swallowed. The clock never depends on the log, and a
//! write that fails is simply dropped. Callers pass text that is already free of
//! personal data; [`log`] additionally runs everything through [`support::redact`].
use crate::support;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

/// Largest size one log file may reach.
pub const MAX_FILE_BYTES: u64 = 1024 * 1024;
/// Number of log files kept, the current one included.
pub const MAX_FILES: usize = 3;
/// A single line is cut here so that one message can never exceed a file.
const MAX_LINE_BYTES: usize = 1024;

/// File name stem of the app's own log; other executables pick their own (see
/// [`RotatingLog::named`]) so they can share the folder without sharing files.
const BASE: &str = "elevenclock-rs";

/// A size-bounded rotating text log inside one folder.
///
/// Files are `elevenclock-rs.log` (current), `elevenclock-rs.1.log` and
/// `elevenclock-rs.2.log` (older). The folder is created on first write.
pub struct RotatingLog {
    directory: PathBuf,
    base: String,
    max_bytes: u64,
    max_files: usize,
    file: Option<File>,
    size: u64,
}

impl RotatingLog {
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self::with_limits(directory, MAX_FILE_BYTES, MAX_FILES)
    }

    /// The same bounds under another file name stem, e.g. `launcher` for
    /// `launcher.log`, `launcher.1.log` and `launcher.2.log`.
    pub fn named(directory: impl Into<PathBuf>, base: &str) -> Self {
        Self {
            base: base.to_owned(),
            ..Self::new(directory)
        }
    }

    /// Smaller limits make rotation testable without writing megabytes.
    pub fn with_limits(directory: impl Into<PathBuf>, max_bytes: u64, max_files: usize) -> Self {
        Self {
            directory: directory.into(),
            base: BASE.to_owned(),
            max_bytes: max_bytes.max(1),
            max_files: max_files.max(1),
            file: None,
            size: 0,
        }
    }

    fn path(&self, index: usize) -> PathBuf {
        file_path(&self.directory, &self.base, index)
    }

    /// Append one line (a newline is added). On error the line is dropped and the
    /// next call starts from a fresh look at the disk.
    pub fn write_line(&mut self, line: &str) -> io::Result<()> {
        let mut text = truncate(line, MAX_LINE_BYTES.min(self.max_bytes as usize - 1)).to_owned();
        text.push('\n');
        let result = self.append(text.as_bytes());
        if result.is_err() {
            // Reopen (and re-measure) next time rather than trust a broken handle.
            self.file = None;
        }
        result
    }

    fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        if self.file.is_none() {
            fs::create_dir_all(&self.directory)?;
            let file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(self.path(0))?;
            self.size = file.metadata()?.len();
            self.file = Some(file);
        }
        if self.size > 0 && self.size + bytes.len() as u64 > self.max_bytes {
            self.rotate()?;
        }
        let file = self
            .file
            .as_mut()
            .ok_or_else(|| io::Error::other("log closed"))?;
        file.write_all(bytes)?;
        self.size += bytes.len() as u64;
        Ok(())
    }

    /// Shift every file one place older, dropping the oldest, and start afresh.
    fn rotate(&mut self) -> io::Result<()> {
        // Release the handle first: Windows will not rename an open file we hold.
        self.file = None;
        let oldest = self.max_files - 1;
        if oldest == 0 {
            // Only one file is allowed: it is simply emptied.
            fs::remove_file(self.path(0))?;
        } else {
            let _ = fs::remove_file(self.path(oldest));
            for index in (0..oldest).rev() {
                match fs::rename(self.path(index), self.path(index + 1)) {
                    Ok(()) => {}
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error),
                }
            }
        }
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.path(0))?;
        self.size = 0;
        self.file = Some(file);
        Ok(())
    }
}

fn file_path(directory: &Path, base: &str, index: usize) -> PathBuf {
    if index == 0 {
        directory.join(format!("{base}.log"))
    } else {
        directory.join(format!("{base}.{index}.log"))
    }
}

/// Cut at a character boundary so the result is still valid UTF-8.
fn truncate(text: &str, limit: usize) -> &str {
    if text.len() <= limit {
        return text;
    }
    let mut end = limit;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

static LOG: Mutex<Option<RotatingLog>> = Mutex::new(None);

/// Start logging into the app's folder. Safe to call when the folder cannot be
/// resolved: logging then stays off and nothing else is affected.
#[cfg(windows)]
pub fn init() {
    if let Ok(directory) = crate::preferences_store::app_data_dir() {
        init_in(directory.join("logs"));
    }
}

/// Start logging into `directory` (used by `init` and by tests).
pub fn init_in(directory: impl Into<PathBuf>) {
    if let Ok(mut slot) = LOG.lock() {
        *slot = Some(RotatingLog::new(directory));
    }
}

/// Whether anything would be written; lets callers skip building messages.
pub fn enabled() -> bool {
    LOG.lock().is_ok_and(|slot| slot.is_some())
}

/// Lines and bytes of the log that the diagnostics report quotes.
pub const RECENT_LINES: usize = 30;
const RECENT_BYTES: u64 = 16 * 1024;

/// The folder the log is written to, once logging is started.
pub fn directory() -> Option<PathBuf> {
    let slot = LOG.lock().ok()?;
    slot.as_ref().map(|log| log.directory.clone())
}

/// The newest log lines, oldest first, for the diagnostics report. They survive a
/// restart of the app, unlike its in-memory history. Empty if nothing can be read.
pub fn recent() -> Vec<String> {
    directory().map_or_else(Vec::new, |directory| {
        recent_in(&directory, RECENT_LINES, RECENT_BYTES)
    })
}

fn recent_in(directory: &Path, max_lines: usize, max_bytes: u64) -> Vec<String> {
    let mut lines = tail(&file_path(directory, BASE, 0), max_bytes);
    if lines.len() < max_lines {
        // Just rotated: continue in the previous file.
        let used: u64 = lines.iter().map(|line| line.len() as u64 + 1).sum();
        let mut older = tail(
            &file_path(directory, BASE, 1),
            max_bytes.saturating_sub(used),
        );
        older.append(&mut lines);
        lines = older;
    }
    lines.drain(..lines.len().saturating_sub(max_lines));
    // Redacted when written; again here in case an older version wrote the line or
    // the file was edited.
    lines.iter().map(|line| support::redact(line)).collect()
}

/// The whole lines within the last `max_bytes` of a file.
fn tail(path: &Path, max_bytes: u64) -> Vec<String> {
    let read = || -> io::Result<Vec<u8>> {
        let mut file = File::open(path)?;
        // One byte more shows whether the first line is whole.
        let start = file.metadata()?.len().saturating_sub(max_bytes + 1);
        file.seek(SeekFrom::Start(start))?;
        let mut bytes = Vec::new();
        file.take(max_bytes + 1).read_to_end(&mut bytes)?;
        if start > 0 {
            let whole = bytes.iter().position(|byte| *byte == b'\n');
            bytes.drain(..whole.map_or(bytes.len(), |end| end + 1));
        }
        Ok(bytes)
    };
    String::from_utf8_lossy(&read().unwrap_or_default())
        .lines()
        .map(|line| line.replace(char::is_control, " "))
        .collect()
}

/// Record one transition. A no-op until logging is started, and never fails.
pub fn log(message: &str) {
    let line = stamped(message);
    if let Ok(mut slot) = LOG.lock()
        && let Some(log) = slot.as_mut()
    {
        let _ = log.write_line(&line);
    }
}

/// Where a panic happened, as `file:line` with the build machine's directories
/// removed: the repository-relative path below `crates/`, the crate-relative path of
/// a dependency, or just the file name. A source path is not user data, but a local
/// build's absolute path can contain a user name, so none of it is kept.
pub fn panic_location(file: &str, line: u32) -> String {
    let file = file.replace('\\', "/");
    let short = if let Some(position) = file.rfind("/crates/") {
        &file[position + 1..]
    } else if let Some(position) = file.find("crates/") {
        &file[position..]
    } else if let Some((_, rest)) = file.split_once("/registry/src/") {
        // `<index>-<hash>/<crate>-<version>/src/lib.rs`: drop the index directory.
        rest.split_once('/').map_or(rest, |(_, krate)| krate)
    } else {
        file.rsplit('/').next().unwrap_or(&file)
    };
    format!("{short}:{line}")
}

/// One log line: the UTC time, then the message on a single line and redacted.
pub fn stamped(message: &str) -> String {
    let flat = message.replace(['\r', '\n'], " ");
    format!("{} {}", timestamp(), support::redact(&flat))
}

fn timestamp() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    i64::try_from(seconds)
        .ok()
        .and_then(|seconds| time::OffsetDateTime::from_unix_timestamp(seconds).ok())
        .map_or_else(
            || "unknown-time".to_owned(),
            |time| {
                format!(
                    "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
                    time.year(),
                    time.month() as u8,
                    time.day(),
                    time.hour(),
                    time.minute(),
                    time.second()
                )
            },
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_named_log_uses_its_own_file_names_beside_the_app_log() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = RotatingLog::new(directory.path());
        let mut other = RotatingLog::named(directory.path(), "launcher");
        app.write_line("app").unwrap();
        other.write_line("launcher").unwrap();
        assert_eq!(
            names(directory.path()),
            ["elevenclock-rs.log", "launcher.log"]
        );
        assert_eq!(
            fs::read_to_string(directory.path().join("launcher.log")).unwrap(),
            "launcher\n"
        );
    }

    fn names(directory: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn recent_lines_are_whole_bounded_redacted_and_continue_across_rotation() {
        let directory = tempfile::tempdir().unwrap();
        let folder = directory.path();
        assert!(recent_in(folder, 5, 1000).is_empty(), "no log yet");
        fs::write(folder.join("elevenclock-rs.1.log"), "one\ntwo\nthree\n").unwrap();
        fs::write(
            folder.join("elevenclock-rs.log"),
            "four\nopened C:\\Users\\someone\\x failed\n",
        )
        .unwrap();
        assert_eq!(
            recent_in(folder, 3, 1000),
            ["three", "four", "opened <path> failed"]
        );
        // The byte bound cuts at a line start, never inside a line.
        fs::write(folder.join("elevenclock-rs.log"), "aaaa\nbbbb\ncccc\n").unwrap();
        assert_eq!(recent_in(folder, 9, 12), ["bbbb", "cccc"]);
        assert_eq!(recent_in(folder, 9, 10), ["bbbb", "cccc"]);
        assert_eq!(recent_in(folder, 2, 1000), ["bbbb", "cccc"]);
    }

    #[test]
    fn rotation_keeps_three_files_none_larger_than_the_limit() {
        let directory = tempfile::tempdir().unwrap();
        let mut log = RotatingLog::with_limits(directory.path(), 100, 3);
        for number in 0..200 {
            log.write_line(&format!("transition number {number:04}"))
                .unwrap();
        }
        assert_eq!(
            names(directory.path()),
            [
                "elevenclock-rs.1.log",
                "elevenclock-rs.2.log",
                "elevenclock-rs.log"
            ]
        );
        for name in names(directory.path()) {
            let size = fs::metadata(directory.path().join(name)).unwrap().len();
            assert!(size <= 100, "{size}");
        }
        // The newest line is in the current file, and older lines were dropped.
        let current = fs::read_to_string(directory.path().join("elevenclock-rs.log")).unwrap();
        assert!(current.contains("transition number 0199"));
        let oldest = fs::read_to_string(directory.path().join("elevenclock-rs.2.log")).unwrap();
        assert!(!oldest.contains("transition number 0000"));
    }

    #[test]
    fn production_limits_are_one_mebibyte_and_three_files() {
        assert_eq!(MAX_FILE_BYTES, 1_048_576);
        assert_eq!(MAX_FILES, 3);
        let directory = tempfile::tempdir().unwrap();
        let mut log = RotatingLog::new(directory.path());
        let line = "x".repeat(1000);
        // About 4 MiB of lines: several rotations, still three files at most.
        for _ in 0..4200 {
            log.write_line(&line).unwrap();
        }
        let names = names(directory.path());
        assert_eq!(names.len(), 3);
        for name in names {
            assert!(fs::metadata(directory.path().join(name)).unwrap().len() <= MAX_FILE_BYTES);
        }
    }

    #[test]
    fn a_long_line_is_cut_and_cannot_exceed_a_file() {
        let directory = tempfile::tempdir().unwrap();
        let mut log = RotatingLog::with_limits(directory.path(), 64, 2);
        log.write_line(&"é".repeat(500)).unwrap();
        let text = fs::read_to_string(directory.path().join("elevenclock-rs.log")).unwrap();
        assert!(text.len() <= 64 && text.ends_with('\n'));
    }

    #[test]
    fn an_existing_oversized_file_is_rotated_before_appending() {
        let directory = tempfile::tempdir().unwrap();
        fs::write(directory.path().join("elevenclock-rs.log"), vec![b'a'; 500]).unwrap();
        let mut log = RotatingLog::with_limits(directory.path(), 100, 3);
        log.write_line("fresh").unwrap();
        assert_eq!(
            fs::read_to_string(directory.path().join("elevenclock-rs.log")).unwrap(),
            "fresh\n"
        );
        assert_eq!(
            fs::metadata(directory.path().join("elevenclock-rs.1.log"))
                .unwrap()
                .len(),
            500
        );
    }

    #[test]
    fn disk_errors_are_reported_to_the_caller_never_panic_and_recover() {
        let directory = tempfile::tempdir().unwrap();
        // A *file* where the log folder should be: the folder cannot be created.
        let blocker = directory.path().join("logs");
        fs::write(&blocker, b"not a folder").unwrap();
        let mut log = RotatingLog::new(&blocker);
        assert!(log.write_line("lost").is_err());
        assert!(log.write_line("lost again").is_err());
        // The obstruction goes away: the very next write works.
        fs::remove_file(&blocker).unwrap();
        log.write_line("back").unwrap();
        assert_eq!(
            fs::read_to_string(blocker.join("elevenclock-rs.log")).unwrap(),
            "back\n"
        );
    }

    #[test]
    fn a_file_that_cannot_be_rotated_fails_the_write_not_the_process() {
        let directory = tempfile::tempdir().unwrap();
        let mut log = RotatingLog::with_limits(directory.path(), 20, 2);
        log.write_line("0123456789").unwrap();
        // Occupy the rotation target with a non-empty folder so the rename fails.
        let target = directory.path().join("elevenclock-rs.1.log");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("keep"), b"x").unwrap();
        assert!(log.write_line("abcdefghij").is_err());
    }

    #[test]
    fn a_panic_location_keeps_no_machine_specific_directory() {
        for (file, expected) in [
            (
                r"crates\clock-windows\src\runtime.rs",
                "crates/clock-windows/src/runtime.rs:42",
            ),
            (
                "crates/clock-core/src/state.rs",
                "crates/clock-core/src/state.rs:42",
            ),
            (
                r"C:\Users\Jorim\work\ElevenClock-rs\crates\clock-app\src\app.rs",
                "crates/clock-app/src/app.rs:42",
            ),
            (
                "/home/jorim/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/time-0.3.55/src/lib.rs",
                "time-0.3.55/src/lib.rs:42",
            ),
            (r"C:\Users\Jorim\other\main.rs", "main.rs:42"),
        ] {
            let text = panic_location(file, 42);
            assert_eq!(text, expected, "{file}");
            assert!(!text.to_lowercase().contains("jorim"), "{text}");
        }
    }

    #[test]
    fn global_log_is_a_no_op_until_started_and_redacts() {
        log("before init is ignored without error");
        let directory = tempfile::tempdir().unwrap();
        init_in(directory.path());
        log(r"opened C:\Users\someone\AppData\Local\thing failed");
        let text = fs::read_to_string(directory.path().join("elevenclock-rs.log")).unwrap();
        assert!(text.contains("<path>"), "{text}");
        assert!(!text.contains("someone"), "{text}");
        assert!(text.starts_with("20"), "{text}");
        // Leave logging off for other tests in this process.
        *LOG.lock().unwrap() = None;
    }
}
