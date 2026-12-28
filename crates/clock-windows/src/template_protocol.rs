//! Per-user `elevenclock:` URL association. It never claims another copy's or
//! program's registration, except one left by a copy that is certainly gone, and
//! removal checks the exact owned command. What the registry and the drive hold is
//! read on Windows; what it means is decided by plain functions, tested on any host.
use std::{io, path::Path};

const DESCRIPTION: &str = "URL:ElevenClock-rs template";
/// What follows the quoted program in a command this app writes.
const TAIL: &str = "\" --template \"%1\"";

/// What registering by default did.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Registration {
    Added,
    AlreadyOn,
    /// Another copy's or program's entry, left as it is.
    OtherOwner,
}

/// The three values that make up a registration; `None` is an absent value.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Registered {
    pub command: Option<String>,
    pub description: Option<String>,
    pub url_protocol: Option<String>,
}

/// How the registration relates to this copy.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Links {
    /// Nothing is in the way: this copy can be registered.
    Off,
    /// Links open this copy.
    On,
    /// Another copy or program owns them.
    Taken,
    /// This app's own entry, for a program that is gone. This copy may take it over.
    Abandoned,
}
impl Links {
    /// The state in the words Settings shows.
    pub fn describe(self) -> &'static str {
        match self {
            Self::On => "Template links are on for this copy.",
            Self::Off => "Template links are off.",
            Self::Taken => {
                "Another copy or program owns template links. Its registration is left alone."
            }
            Self::Abandoned => {
                "Template links point to a copy that is gone. Turn them on to use this copy."
            }
        }
    }
}

/// Decide the state for the copy whose command is `expected`. `gone` answers whether
/// another program is certainly gone, and is only asked for an entry in this app's
/// own form.
pub fn links(registered: &Registered, expected: &str, gone: impl FnOnce(&str) -> bool) -> Links {
    let description = registered.description.as_deref();
    let protocol = registered.url_protocol.as_deref();
    let unclaimed =
        description.is_none_or(|value| value == DESCRIPTION) && protocol.is_none_or(str::is_empty);
    match registered.command.as_deref() {
        None if unclaimed => Links::Off,
        Some(command) if command == expected && unclaimed => {
            if protocol.is_some() {
                Links::On
            } else {
                Links::Off
            }
        }
        Some(command)
            if description == Some(DESCRIPTION)
                && protocol == Some("")
                && own_program(command).is_some_and(gone) =>
        {
            Links::Abandoned
        }
        _ => Links::Taken,
    }
}

/// Whether Settings asks to turn links on when the user opens the website editor.
pub fn should_offer(links: Links, managed: bool, declined: bool) -> bool {
    !managed && !declined && matches!(links, Links::Off | Links::Abandoned)
}

/// The program of a command in exactly the form [`command`] writes, when it is on a
/// drive letter. Network and device paths are not returned: they cannot be checked.
fn own_program(command: &str) -> Option<&str> {
    let program = command.strip_prefix('"')?.strip_suffix(TAIL)?;
    let drive =
        matches!(program.as_bytes(), [letter, b':', b'\\', ..] if letter.is_ascii_alphabetic());
    (drive && acceptable(program)).then_some(program)
}

/// The characters a registered program path may have.
fn acceptable(text: &str) -> bool {
    !text
        .chars()
        .any(|c| matches!(c, '"' | '%') || c.is_control())
        && text.to_ascii_lowercase().ends_with(".exe")
}

/// What is at one path, without following it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Found {
    /// Windows says there is nothing there.
    Missing,
    /// An ordinary file or folder.
    Plain,
    /// A junction, symbolic link, mounted volume or other reparse point.
    Link,
    /// Access denied or any other error.
    Unknown,
}

/// Whether `program` (`X:\...`) is certainly gone: its drive is a local fixed drive that
/// is present, and Windows reports the file or one of its folders as not found. The path
/// is walked from the root and the walk stops at the first link, so a link to a network
/// location is never followed.
pub fn certainly_gone(
    program: &str,
    fixed_drive: impl FnOnce(&str) -> bool,
    mut look: impl FnMut(&str) -> Found,
) -> bool {
    let (Some(root), Some(rest)) = (program.get(..3), program.get(3..)) else {
        return false;
    };
    // Windows would read these differently from their text, so they cannot be checked.
    let unclear = rest.split('\\').any(|part| {
        matches!(part, "" | "." | "..") || part.ends_with(['.', ' ']) || part.contains(['/', ':'])
    });
    if unclear || !fixed_drive(root) {
        return false;
    }
    let mut path = root.to_owned();
    for part in rest.split('\\') {
        path.push_str(part);
        match look(&path) {
            Found::Missing => return true,
            Found::Plain => path.push('\\'),
            Found::Link | Found::Unknown => return false,
        }
    }
    false
}

pub fn command(exe: &Path) -> io::Result<String> {
    let text = exe
        .to_str()
        .ok_or_else(|| io::Error::other("executable unavailable"))?;
    if !exe.is_absolute() || !acceptable(text) {
        return Err(io::Error::other("executable unavailable"));
    }
    Ok(format!("\"{text}{TAIL}"))
}
#[cfg(windows)]
mod native {
    use super::*;
    use crate::bindings::*;
    use windows_core::{HSTRING, PCWSTR};
    const ROOT: &str = r"Software\Classes\elevenclock";
    fn read(root: &str) -> io::Result<Option<String>> {
        read_value(&format!(r"{root}\shell\open\command"), "")
    }
    fn read_value(root: &str, name: &str) -> io::Result<Option<String>> {
        let path = HSTRING::from(root);
        let mut data = vec![0u16; 4096];
        let mut bytes = (data.len() * 2) as u32;
        let mut kind = 0;
        // SAFETY: fixed bounded UTF-16 output and live type/length slots.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                &path,
                &HSTRING::from(name),
                RRF_RT_ANY as u32,
                Some(&mut kind),
                Some(data.as_mut_ptr().cast()),
                Some(&mut bytes),
            )
        };
        if status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND {
            return Ok(None);
        }
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status));
        }
        if kind != REG_SZ || !bytes.is_multiple_of(2) {
            return Err(io::Error::other("unrecognized handler"));
        }
        let data = data
            .get(..bytes as usize / 2)
            .ok_or_else(|| io::Error::other("invalid handler"))?;
        let data = data.strip_suffix(&[0]).unwrap_or(data);
        Ok(Some(String::from_utf16(data).map_err(io::Error::other)?))
    }
    fn write(root: &str, name: &str, text: &str) -> io::Result<()> {
        let mut key = HKEY::default();
        // SAFETY: per-user fixed-owned/scratch key. Handle is closed on all paths.
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                &HSTRING::from(root),
                None,
                PCWSTR::null(),
                0,
                KEY_SET_VALUE as u32,
                None,
                &mut key,
                None,
            )
        };
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status));
        }
        let bytes: Vec<u8> = text
            .encode_utf16()
            .chain(Some(0))
            .flat_map(u16::to_le_bytes)
            .collect();
        let status = unsafe {
            RegSetValueExW(
                key,
                &HSTRING::from(name),
                None,
                REG_SZ,
                Some(bytes.as_ptr()),
                bytes.len() as u32,
            )
        };
        unsafe {
            let _ = RegCloseKey(key);
        }
        if status == 0 {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(status))
        }
    }
    fn registered(root: &str) -> io::Result<Registered> {
        Ok(Registered {
            command: read(root)?,
            description: read_value(root, "")?,
            url_protocol: read_value(root, "URL Protocol")?,
        })
    }
    /// Only a drive's own type and the attributes of paths on it are read; the
    /// registered program is never opened or run.
    fn gone(program: &str) -> bool {
        certainly_gone(
            program,
            |root| {
                // SAFETY: a NUL-terminated string that outlives the call.
                unsafe { GetDriveTypeW(&HSTRING::from(root)) == DRIVE_FIXED as u32 }
            },
            |path| {
                // The prefix keeps long paths from reading as "not found".
                let path = HSTRING::from(format!(r"\\?\{path}"));
                // SAFETY: as above; the error is read right after the call.
                let (attributes, error) = unsafe { (GetFileAttributesW(&path), GetLastError()) };
                if attributes == u32::MAX {
                    if error == ERROR_FILE_NOT_FOUND as u32 || error == ERROR_PATH_NOT_FOUND as u32
                    {
                        Found::Missing
                    } else {
                        Found::Unknown
                    }
                } else if attributes & FILE_ATTRIBUTE_REPARSE_POINT as u32 != 0 {
                    Found::Link
                } else {
                    Found::Plain
                }
            },
        )
    }
    fn state_at(root: &str, exe: &Path) -> io::Result<Links> {
        Ok(links(&registered(root)?, &command(exe)?, gone))
    }
    fn set(root: &str, exe: &Path, enabled: bool) -> io::Result<()> {
        let expected = command(exe)?;
        let existing = registered(root)?;
        let allowed = match links(&existing, &expected, gone) {
            Links::On | Links::Off => true,
            Links::Abandoned => enabled,
            Links::Taken => false,
        };
        if !allowed {
            return Err(io::Error::other(
                "Another copy or program owns template links. Its registration was preserved.",
            ));
        }
        let existing = existing.command;
        if enabled {
            write(root, "", DESCRIPTION)?;
            write(root, "URL Protocol", "")?;
            write(&format!(r"{root}\shell\open\command"), "", &expected)
        } else if existing.is_some() {
            delete_value(&format!(r"{root}\shell\open\command"), "")?;
            delete_value(root, "URL Protocol")?;
            delete_value(root, "")?;
            // Empty-key deletion preserves unrelated values, verbs and subkeys.
            for suffix in [r"\shell\open\command", r"\shell\open", r"\shell", ""] {
                // SAFETY: pruning is optional and only an empty key is removed.
                unsafe {
                    let _ = SHDeleteEmptyKeyW(
                        HKEY_CURRENT_USER,
                        &HSTRING::from(format!("{root}{suffix}")),
                    );
                }
            }
            Ok(())
        } else {
            Ok(())
        }
    }
    /// The registration as it is now, for the copy at `exe`.
    pub fn state(exe: &Path) -> io::Result<Links> {
        state_at(ROOT, exe)
    }
    fn delete_value(root: &str, name: &str) -> io::Result<()> {
        let mut key = HKEY::default();
        // SAFETY: fixed-owned/scratch registry paths; handle closed on all paths.
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                &HSTRING::from(root),
                None,
                KEY_SET_VALUE as u32,
                &mut key,
            )
        };
        if status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND {
            return Ok(());
        }
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status));
        }
        let status = unsafe { RegDeleteValueW(key, &HSTRING::from(name)) };
        unsafe {
            let _ = RegCloseKey(key);
        }
        if status == 0 || status == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(status))
        }
    }
    pub fn set_enabled(exe: &Path, enabled: bool) -> io::Result<()> {
        set(ROOT, exe, enabled)?;
        notify();
        Ok(())
    }
    fn notify() {
        // SAFETY: notify the shell of the association change, with no pointers or
        // resources retained by the call.
        unsafe {
            SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST as u32, None, None);
        }
    }
    fn register_at(root: &str, exe: &Path) -> io::Result<Registration> {
        match state_at(root, exe)? {
            Links::On => Ok(Registration::AlreadyOn),
            Links::Off => {
                set(root, exe, true)?;
                Ok(Registration::Added)
            }
            Links::Taken | Links::Abandoned => Ok(Registration::OtherOwner),
        }
    }
    /// Register `exe` only when nothing is in the way. The managed launcher's default;
    /// an entry left by another copy stays for the user to decide in Settings.
    pub fn register_if_free(exe: &Path) -> io::Result<Registration> {
        let result = register_at(ROOT, exe)?;
        if result == Registration::Added {
            notify();
        }
        Ok(result)
    }
    fn remove_owned(root: &str, exe: &Path) -> io::Result<bool> {
        if read(root)?.as_deref() != Some(command(exe)?.as_str()) {
            return Ok(false);
        }
        set(root, exe, false)?;
        Ok(true)
    }
    pub fn remove_if_owned(exe: &Path) -> io::Result<bool> {
        let removed = remove_owned(ROOT, exe)?;
        if removed {
            notify();
        }
        Ok(removed)
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn an_entry_is_taken_over_only_when_its_program_is_gone() {
            let root = format!(
                r"Software\ElevenClock-rs-tests\template-takeover-{}",
                std::process::id()
            );
            let folder = tempfile::tempdir().unwrap();
            let here = folder.path().join("elevenclock-rs.exe");
            let other = folder.path().join("other").join("elevenclock-rs.exe");
            assert_eq!(register_at(&root, &other).unwrap(), Registration::Added);
            assert_eq!(state_at(&root, &here).unwrap(), Links::Abandoned);
            assert_eq!(register_at(&root, &here).unwrap(), Registration::OtherOwner);
            assert!(set(&root, &here, false).is_err());

            std::fs::create_dir(other.parent().unwrap()).unwrap();
            std::fs::write(&other, b"other copy").unwrap();
            assert_eq!(state_at(&root, &here).unwrap(), Links::Taken);
            assert!(set(&root, &here, true).is_err());
            assert_eq!(read(&root).unwrap(), Some(command(&other).unwrap()));

            std::fs::remove_file(&other).unwrap();
            set(&root, &here, true).unwrap();
            assert_eq!(state_at(&root, &here).unwrap(), Links::On);
            assert_eq!(register_at(&root, &here).unwrap(), Registration::AlreadyOn);
            // SAFETY: remove only this test's isolated scratch tree.
            assert_eq!(
                unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&root)) },
                0
            );
        }

        #[test]
        fn per_user_registration_round_trip_preserves_other_handlers() {
            let root = format!(
                r"Software\ElevenClock-rs-tests\template-protocol-{}",
                std::process::id()
            );
            // It exists, so no other copy may take the entry over.
            let folder = tempfile::tempdir().unwrap();
            let exe = folder.path().join("elevenclock-rs.exe");
            let exe = exe.as_path();
            std::fs::write(exe, b"registered copy").unwrap();
            set(&root, exe, true).unwrap();
            assert_eq!(read(&root).unwrap(), Some(command(exe).unwrap()));
            assert!(set(&root, Path::new(r"C:\Other\other.exe"), true).is_err());
            assert!(set(&root, Path::new(r"C:\Other\other.exe"), false).is_err());
            assert!(!remove_owned(&root, Path::new(r"C:\Other\other.exe")).unwrap());
            assert_eq!(read(&root).unwrap(), Some(command(exe).unwrap()));
            assert!(remove_owned(&root, exe).unwrap());
            assert_eq!(read(&root).unwrap(), None);
            for (name, value) in [("", "Another program"), ("URL Protocol", "foreign")] {
                write(&root, name, value).unwrap();
                assert!(set(&root, exe, true).is_err());
                assert_eq!(read_value(&root, name).unwrap().as_deref(), Some(value));
                assert_eq!(read(&root).unwrap(), None);
                write(
                    &format!(r"{root}\shell\open\command"),
                    "",
                    &command(exe).unwrap(),
                )
                .unwrap();
                assert!(remove_owned(&root, exe).is_err());
                assert_eq!(read_value(&root, name).unwrap().as_deref(), Some(value));
                // SAFETY: this test owns the isolated scratch key.
                assert_eq!(
                    unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&root)) },
                    0
                );
            }
            set(&root, exe, true).unwrap();
            assert!(state_at(&root, exe).unwrap() == Links::On);
            delete_value(&root, "").unwrap();
            assert!(state_at(&root, exe).unwrap() == Links::On); // description is optional
            delete_value(&root, "URL Protocol").unwrap();
            assert_ne!(state_at(&root, exe).unwrap(), Links::On);
            write(&root, "URL Protocol", "foreign").unwrap();
            assert_ne!(state_at(&root, exe).unwrap(), Links::On);
            write(&root, "URL Protocol", "").unwrap();
            write(&root, "", "foreign").unwrap();
            assert_ne!(state_at(&root, exe).unwrap(), Links::On);
            write(&root, "", DESCRIPTION).unwrap();
            write(&root, "Other value", "keep").unwrap();
            let command_key = format!(r"{root}\shell\open\command");
            write(&command_key, "Other value", "keep command metadata").unwrap();
            let sibling = format!(r"{root}\shell\other\command");
            write(&sibling, "", "keep other verb").unwrap();
            assert!(remove_owned(&root, exe).unwrap());
            assert_ne!(state_at(&root, exe).unwrap(), Links::On);
            assert_eq!(read(&root).unwrap(), None);
            assert_eq!(
                read_value(&root, "Other value").unwrap().as_deref(),
                Some("keep")
            );
            assert_eq!(
                read_value(&command_key, "Other value").unwrap().as_deref(),
                Some("keep command metadata")
            );
            assert_eq!(
                read_value(&sibling, "").unwrap().as_deref(),
                Some("keep other verb")
            );
            // SAFETY: remove only this test's isolated scratch tree.
            assert_eq!(
                unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&root)) },
                0
            );
        }
    }
}
#[cfg(windows)]
pub use native::{register_if_free, remove_if_owned, set_enabled, state};
#[cfg(test)]
mod tests;
