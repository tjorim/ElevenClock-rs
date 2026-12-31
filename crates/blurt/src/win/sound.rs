//! Register SlickClock's sound events, and play whatever Windows has for them now.
use super::util::wide;
use crate::sound::{self, Chosen, Event, APP, EVENTS};
use std::{
    cell::RefCell,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
    Media::Audio::{
        PlaySoundW, SND_ALIAS, SND_APPLICATION, SND_ASYNC, SND_FILENAME, SND_NODEFAULT,
    },
    System::{
        Diagnostics::Debug::MessageBeep,
        Environment::ExpandEnvironmentStringsW,
        Registry::{
            RegCloseKey, RegCreateKeyExW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
            HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE, REG_SZ,
        },
    },
    UI::WindowsAndMessaging::MB_ICONASTERISK,
};

/// Make the events show in Windows Sound settings. A failure here is ignored: the rest of the program still runs.
pub fn register() {
    for event in EVENTS {
        let _ = register_one(event);
    }
}

/// Play the sound chosen for this event. False if none is chosen, or it could not be played.
pub fn play(event: Event) -> bool {
    let current = current(event).unwrap_or_default();
    match sound::chosen(&current) {
        Chosen::Silent => false,
        chosen => {
            // The registered event, as Windows Sound settings stores it.
            play_app(event)
                || match chosen {
                    Chosen::File(path) => play_file(&expand(&path)),
                    Chosen::Alias(alias) => play_alias(&alias),
                    Chosen::Silent => false,
                }
        }
    }
}

/// The hourly chime: the chosen sound, or the usual Windows beep if none is set.
pub fn chime() {
    if !play(sound::HOURLY_CHIME) {
        // SAFETY: plays the sound Windows uses for this, and returns at once.
        unsafe { MessageBeep(MB_ICONASTERISK) };
    }
}

pub fn command_success() {
    play(sound::COMMAND_SUCCESS);
}
pub fn command_failure() {
    play(sound::COMMAND_FAILURE);
}
pub fn notes_drop() {
    play(sound::NOTES_DROP);
}

fn register_one(event: Event) -> Result<(), ()> {
    set_sz(&format!(r"AppEvents\Schemes\Apps\{APP}"), None, APP)?;
    set_sz(
        &format!(r"AppEvents\EventLabels\{}", event.name),
        None,
        event.label,
    )?;
    let scheme = format!(r"AppEvents\Schemes\Apps\{APP}\{}", event.name);
    // Empty, so the command and drop events start silent, and the chime can keep its beep.
    if !value_there(&format!(r"{scheme}\.Default")) {
        set_sz(&format!(r"{scheme}\.Default"), None, "")?;
    }
    if sound::write_current(value_there(&format!(r"{scheme}\.Current"))) {
        set_sz(&format!(r"{scheme}\.Current"), None, "")?;
    }
    Ok(())
}

fn play_app(event: Event) -> bool {
    let name = wide(event.name);
    // SAFETY: the name ends in a zero and outlives the call, which returns at once.
    unsafe {
        PlaySoundW(
            name.as_ptr(),
            null_mut(),
            SND_ALIAS | SND_APPLICATION | SND_ASYNC | SND_NODEFAULT,
        ) != 0
    }
}

fn play_alias(alias: &str) -> bool {
    play_kept(alias, SND_ALIAS | SND_ASYNC | SND_NODEFAULT)
}
fn play_file(path: &str) -> bool {
    play_kept(path, SND_FILENAME | SND_ASYNC | SND_NODEFAULT)
}

/// Keep the string alive: `PlaySound` with `SND_ASYNC` may still be reading it after it returns.
fn play_kept(sound: &str, flags: u32) -> bool {
    KEPT.with_borrow_mut(|kept| {
        *kept = wide(sound);
        // SAFETY: `kept` stays in place until the next sound, which is after this one has started.
        unsafe { PlaySoundW(kept.as_ptr(), null_mut(), flags) != 0 }
    })
}

thread_local! {
    static KEPT: RefCell<Vec<u16>> = const { RefCell::new(Vec::new()) };
}

fn current(event: Event) -> Option<String> {
    let base = format!(r"AppEvents\Schemes\Apps\{APP}\{}", event.name);
    read_sz(&format!(r"{base}\.Current"), None)
        .or_else(|| read_sz(&format!(r"{base}\.current"), None))
}

fn expand(s: &str) -> String {
    let src = wide(s);
    let mut dst = vec![0u16; 1024];
    // SAFETY: both buffers end in a zero, and `dst` is as long as it says.
    let n = unsafe { ExpandEnvironmentStringsW(src.as_ptr(), dst.as_mut_ptr(), dst.len() as u32) };
    if n == 0 || n as usize > dst.len() {
        s.to_owned()
    } else {
        String::from_utf16_lossy(&dst[..n as usize - 1])
    }
}

struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe { RegCloseKey(self.0) };
    }
}

fn create(path: &str) -> Result<Key, ()> {
    let mut key = null_mut();
    let path = wide(path);
    // SAFETY: the path ends in a zero, and `key` is written only on success.
    let err = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            path.as_ptr(),
            0,
            null(),
            REG_OPTION_NON_VOLATILE,
            KEY_READ | KEY_WRITE,
            null(),
            &mut key,
            null_mut(),
        )
    };
    (err == ERROR_SUCCESS).then_some(Key(key)).ok_or(())
}

fn open(path: &str) -> Result<Key, ()> {
    let mut key = null_mut();
    let path = wide(path);
    // SAFETY: as in `create`.
    let err = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, KEY_READ, &mut key) };
    (err == ERROR_SUCCESS).then_some(Key(key)).ok_or(())
}

fn set_sz(path: &str, name: Option<&str>, value: &str) -> Result<(), ()> {
    let key = create(path)?;
    let name = name.map(wide);
    let data = wide(value);
    // SAFETY: the name and the data, with their zeros, outlive the call. The size is in bytes.
    let err = unsafe {
        RegSetValueExW(
            key.0,
            name.as_ref().map_or(null(), |n| n.as_ptr()),
            0,
            REG_SZ,
            data.as_ptr() as *const u8,
            (data.len() * 2) as u32,
        )
    };
    (err == ERROR_SUCCESS).then_some(()).ok_or(())
}

fn value_there(path: &str) -> bool {
    read_raw(path, None).is_some()
}

fn read_sz(path: &str, name: Option<&str>) -> Option<String> {
    let (kind, data) = read_raw(path, name)?;
    if kind != REG_SZ && kind != REG_EXPAND_SZ {
        return None;
    }
    let units: Vec<u16> = data
        .as_chunks()
        .0
        .iter()
        .map(|b| u16::from_ne_bytes(*b))
        .collect();
    Some(
        String::from_utf16_lossy(&units)
            .trim_end_matches('\0')
            .to_owned(),
    )
}

fn read_raw(path: &str, name: Option<&str>) -> Option<(u32, Vec<u8>)> {
    let key = open(path).ok()?;
    let name = name.map(wide);
    let mut kind = 0;
    let mut size = 0u32;
    // SAFETY: asking for the size writes only `kind` and `size`.
    let err = unsafe {
        RegQueryValueExW(
            key.0,
            name.as_ref().map_or(null(), |n| n.as_ptr()),
            null(),
            &mut kind,
            null_mut(),
            &mut size,
        )
    };
    if err == ERROR_FILE_NOT_FOUND {
        return None;
    }
    if err != ERROR_SUCCESS && size == 0 {
        return None;
    }
    let mut data = vec![0u8; size as usize];
    // SAFETY: `data` is as long as `size`, which the first call filled in.
    let err = unsafe {
        RegQueryValueExW(
            key.0,
            name.as_ref().map_or(null(), |n| n.as_ptr()),
            null(),
            &mut kind,
            data.as_mut_ptr(),
            &mut size,
        )
    };
    (err == ERROR_SUCCESS).then_some((kind, data))
}
