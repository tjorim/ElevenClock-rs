//! Writing files so that an interruption never damages what is already there.
use crate::sha256;
use clock_windows::preferences_store::{replace, replace_now};
use std::{
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

/// Larger than any build of the app; stops a wrong file from filling memory.
pub const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;
/// Antivirus scanners often hold a freshly written executable for a moment, and
/// writers racing for the same target make Windows answer "access denied" until
/// the winner is done; many short retries ride both out within about a second.
const REPLACE_ATTEMPTS: u32 = 20;
const REPLACE_PAUSE: Duration = Duration::from_millis(50);

/// Reads a whole file, refusing one larger than [`MAX_FILE_BYTES`].
pub fn read_limited(path: &Path) -> io::Result<Vec<u8>> {
    let file = fs::File::open(path)?;
    if file.metadata()?.len() > MAX_FILE_BYTES {
        return Err(io::Error::other("file is too large"));
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(io::Error::other("file is too large"));
    }
    Ok(bytes)
}

/// A temporary file this launcher names `<target>.tmp-<pid>-<hex>-<n>`; `target` is
/// the app, the launcher or a staged update. Nothing else matches: neighbours of
/// ours stay.
fn is_staged_copy(name: &str) -> bool {
    use clock_windows::sweep::{digits, hex};
    let Some((target, rest)) = name.rsplit_once(".tmp-") else {
        return false;
    };
    let mut parts = rest.split('-');
    let well_formed = matches!(
        (parts.next(), parts.next(), parts.next(), parts.next()),
        (Some(pid), Some(nanos), Some(attempt), None)
            if digits(pid) && hex(nanos) && digits(attempt)
    );
    well_formed
        && (target == crate::source::APP_EXE
            || target == crate::source::LAUNCHER_EXE
            || staged_update_digest(target).is_some())
}

/// A downloaded-but-not-yet-applied app: `elevenclock-rs.exe.staged-<sha-256>`. The
/// name carries the hash, so a copy that was damaged later is recognized without the
/// share. (It is not the `.exe` name, so nothing can start it by mistake.)
const STAGED_UPDATE_PREFIX: &str = "elevenclock-rs.exe.staged-";

/// The digest in a staged update's file name, when `name` is exactly such a name.
fn staged_update_digest(name: &str) -> Option<sha256::Digest> {
    let hex = name.strip_prefix(STAGED_UPDATE_PREFIX)?;
    // Lowercase only, as `to_hex` writes it: one spelling per file.
    if hex.bytes().any(|byte| byte.is_ascii_uppercase()) {
        return None;
    }
    sha256::from_hex(hex)
}

pub fn staged_update_path(folder: &Path, digest: &sha256::Digest) -> PathBuf {
    folder.join(format!("{STAGED_UPDATE_PREFIX}{}", sha256::to_hex(digest)))
}

/// Every staged update in `folder` with the digest its name claims.
pub fn staged_updates(folder: &Path) -> Vec<(PathBuf, sha256::Digest)> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut found: Vec<_> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let digest = staged_update_digest(entry.file_name().to_str()?)?;
            // Regular files only; a link or folder with this name is not ours.
            let metadata = fs::symlink_metadata(entry.path()).ok()?;
            metadata.is_file().then(|| (entry.path(), digest))
        })
        .collect();
    found.sort();
    found
}

/// Removes every staged update except the one with digest `keep`. Best effort.
pub fn discard_staged_updates(folder: &Path, keep: Option<&sha256::Digest>) {
    for (path, digest) in staged_updates(folder) {
        if keep != Some(&digest) {
            let _ = fs::remove_file(path);
        }
    }
}

/// A staged copy is removed on every failure path, so one this old comes from a
/// launcher that was killed (power loss, sign-out). Another launcher may be staging
/// right now, so a run only touches the stale ones.
const STALE_STAGED: Duration = Duration::from_secs(24 * 60 * 60);

/// Remove staged copies of the app and the launcher that were abandoned long ago.
pub fn sweep_stale_staged(folder: &Path) -> usize {
    clock_windows::sweep::remove_older_than(
        folder,
        &is_staged_copy,
        std::time::SystemTime::now(),
        STALE_STAGED,
    )
}

/// Remove every staged copy and staged update; for `--uninstall`, which is removing
/// their owner.
pub fn remove_staged(folder: &Path) -> usize {
    clock_windows::sweep::remove_all(folder, &|name| {
        is_staged_copy(name) || staged_update_digest(name).is_some()
    })
}

/// The hash of the file at `path`, or `None` when it cannot be read.
pub fn hash_of(path: &Path) -> Option<sha256::Digest> {
    read_limited(path).ok().map(|bytes| sha256::digest(&bytes))
}

/// A new, empty file next to `target`, named so that it cannot clash with anything.
fn create_temporary(target: &Path) -> io::Result<(fs::File, PathBuf)> {
    let name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("file");
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.subsec_nanos());
    for attempt in 0..8u32 {
        let temporary = target.with_file_name(format!(
            "{name}.tmp-{}-{nanos:x}-{attempt}",
            std::process::id()
        ));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
        {
            Ok(file) => return Ok((file, temporary)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::other("no free temporary file name"))
}

/// Puts `bytes` at `target`: write a temporary file beside it, flush it, read it back
/// and compare hashes, then replace `target` in one step. `before_replace` runs just
/// before that step (tests use it to simulate an interruption). On any failure the
/// temporary file is removed and `target` is exactly as it was.
pub fn install(
    target: &Path,
    bytes: &[u8],
    before_replace: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    let staged = stage(target, bytes)?;
    let result = before_replace().and_then(|()| place(&staged, target));
    if result.is_err() {
        let _ = fs::remove_file(&staged);
    }
    result
}

/// Writes `bytes` to a temporary file beside `target`, flushes it and reads it back.
/// The temporary file is removed again when any of that fails.
fn stage(target: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
    if let Some(folder) = target.parent() {
        fs::create_dir_all(folder)?;
    }
    let (mut file, temporary) = create_temporary(target)?;
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        // Windows will not move a file that is still open here.
        drop(file);
        if hash_of(&temporary) != Some(sha256::digest(bytes)) {
            return Err(io::Error::other("the copy does not match its source"));
        }
        Ok(())
    })();
    match result {
        Ok(()) => Ok(temporary),
        Err(error) => {
            let _ = fs::remove_file(&temporary);
            Err(error)
        }
    }
}

/// Replaces `target` with the staged file, retrying while a scanner holds either.
fn place(staged: &Path, target: &Path) -> io::Result<()> {
    let mut attempt = 1;
    loop {
        match replace(staged, target) {
            Err(_) if attempt < REPLACE_ATTEMPTS => {
                attempt += 1;
                std::thread::sleep(REPLACE_PAUSE);
            }
            other => return other,
        }
    }
}

/// Like [`install`], for a file that may be the running program itself. Windows will
/// not replace a running executable but does let it be renamed, so when the first try
/// fails the old file is moved to `parked` and the new one takes its place. The new
/// file is written and verified before anything is moved, so only two renames are
/// left between the old file and the new one. `parked` is deleted again on a later
/// run, when the program that held it has ended.
pub fn install_running(
    target: &Path,
    parked: &Path,
    bytes: &[u8],
    mut before_replace: impl FnMut() -> io::Result<()>,
) -> io::Result<()> {
    let staged = stage(target, bytes)?;
    // Waiting does not help while the program runs, so the first round does not wait.
    // The second one does, for a scanner that holds a file.
    let result = swap(target, parked, || {
        before_replace().and_then(|()| replace_now(&staged, target))
    })
    .or_else(|_| {
        swap(target, parked, || {
            before_replace().and_then(|()| place(&staged, target))
        })
    });
    if result.is_err() {
        let _ = fs::remove_file(&staged);
    }
    result
}

/// Runs `attempt`, and once more with `target` moved out of the way when it fails.
fn swap(
    target: &Path,
    parked: &Path,
    mut attempt: impl FnMut() -> io::Result<()>,
) -> io::Result<()> {
    match attempt() {
        Err(first) if target.exists() => {
            let _ = fs::remove_file(parked);
            match fs::rename(target, parked) {
                Err(_) => Err(first),
                Ok(()) => {
                    let second = attempt();
                    if second.is_err() {
                        // Put the old file back rather than leave no launcher at all.
                        let _ = fs::rename(parked, target);
                    }
                    second
                }
            }
        }
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leftovers(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn install_creates_folders_and_replaces_content() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("a").join("b").join("app.exe");
        install(&target, b"one", || Ok(())).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"one");
        install(&target, b"two", || Ok(())).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"two");
        assert_eq!(leftovers(target.parent().unwrap()), ["app.exe"]);
    }

    #[test]
    fn an_interruption_before_the_replace_keeps_the_old_file_and_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("app.exe");
        fs::write(&target, b"old").unwrap();
        let error = install(&target, b"new", || Err(io::Error::other("cut")));
        assert!(error.is_err());
        assert_eq!(fs::read(&target).unwrap(), b"old");
        assert_eq!(leftovers(dir.path()), ["app.exe"]);
    }

    #[test]
    fn a_failed_replace_cleans_up() {
        let dir = tempfile::tempdir().unwrap();
        // A non-empty folder where the file should go cannot be replaced.
        let target = dir.path().join("app.exe");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("keep"), b"x").unwrap();
        assert!(install(&target, b"new", || Ok(())).is_err());
        assert_eq!(leftovers(dir.path()), ["app.exe"]);
    }

    #[test]
    fn a_running_file_is_parked_and_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let (target, parked) = (dir.path().join("l.exe"), dir.path().join("l.exe.old"));
        fs::write(&target, b"old").unwrap();
        fs::write(&parked, b"older").unwrap();
        // The first replace fails (as it does for a program that is running).
        let mut calls = 0;
        install_running(&target, &parked, b"new", || {
            calls += 1;
            if calls == 1 {
                Err(io::Error::other("in use"))
            } else {
                Ok(())
            }
        })
        .unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new");
        assert_eq!(fs::read(&parked).unwrap(), b"old");
        assert_eq!(leftovers(dir.path()), ["l.exe", "l.exe.old"]);
    }

    #[cfg(windows)]
    #[test]
    fn a_program_that_runs_is_replaced_without_waiting_for_it() {
        use std::process::{Command, Stdio};
        let dir = tempfile::tempdir().unwrap();
        let (target, parked) = (dir.path().join("l.exe"), dir.path().join("l.exe.old"));
        let shell = Path::new(&std::env::var_os("SystemRoot").unwrap()).join("System32\\cmd.exe");
        fs::copy(shell, &target).unwrap();
        // It waits for a line that never comes.
        let mut running = Command::new(&target)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let started = std::time::Instant::now();
        let result = install_running(&target, &parked, b"new", || Ok(()));
        let took = started.elapsed();
        running.kill().unwrap();
        running.wait().unwrap();
        result.unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new");
        assert!(parked.exists());
        assert!(took < Duration::from_secs(2), "{took:?}");
    }

    #[test]
    fn when_parking_does_not_help_the_old_file_stays() {
        let dir = tempfile::tempdir().unwrap();
        let (target, parked) = (dir.path().join("l.exe"), dir.path().join("l.exe.old"));
        fs::write(&target, b"old").unwrap();
        let result = install_running(&target, &parked, b"new", || Err(io::Error::other("no")));
        assert!(result.is_err());
        assert_eq!(fs::read(&target).unwrap(), b"old");
        assert_eq!(leftovers(dir.path()), ["l.exe"]);
    }

    #[test]
    fn oversized_files_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("big");
        let file = fs::File::create(&path).unwrap();
        file.set_len(MAX_FILE_BYTES + 1).unwrap();
        assert!(read_limited(&path).is_err());
        assert_eq!(hash_of(&path), None);
    }
}
