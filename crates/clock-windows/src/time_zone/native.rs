//! Windows-only: enumeration, display names and the conversion itself.
use super::{Zone, sort};
use crate::{
    bindings::*,
    clock_time::{self, Civil},
};
use time::{OffsetDateTime, UtcOffset};
use windows_core::{PCWSTR, PWSTR, w};

/// One zone's rules. A copy of what Windows returned; converting with it reads
/// the rules of the instant's year.
#[derive(Clone, Copy)]
pub(crate) struct Rules(DYNAMIC_TIME_ZONE_INFORMATION);

/// Every zone of this PC, as Windows' settings lists them.
pub fn list() -> Vec<Zone> {
    let mut zones: Vec<Zone> = entries()
        .filter_map(|entry| {
            let key = text(&entry.TimeZoneKeyName)?;
            Some(Zone {
                name: display_name(&key).unwrap_or_else(|| key.clone()),
                offset: -entry.Bias,
                key,
            })
        })
        .collect();
    sort(&mut zones);
    zones
}

/// The rules of the zone with this key name; `None` if this PC does not have it.
pub(crate) fn rules(key: &str) -> Option<Rules> {
    entries()
        .find(|entry| text(&entry.TimeZoneKeyName).as_deref() == Some(key))
        .map(Rules)
}

/// The instant `at` in the zone with this key name, its rules read now.
pub fn time_in(key: &str, at: OffsetDateTime) -> Option<OffsetDateTime> {
    rules(key)?.at(at)
}

impl Rules {
    /// The instant `at` in this zone; `None` if Windows cannot convert it.
    pub(crate) fn at(&self, at: OffsetDateTime) -> Option<OffsetDateTime> {
        let utc = at.to_offset(UtcOffset::UTC);
        let universal = SYSTEMTIME {
            wYear: u16::try_from(utc.year()).ok()?,
            wMonth: u8::from(utc.month()).into(),
            wDay: utc.day().into(),
            wHour: utc.hour().into(),
            wMinute: utc.minute().into(),
            wSecond: utc.second().into(),
            ..Default::default()
        };
        let mut local = SYSTEMTIME::default();
        // SAFETY: the structures outlive the call.
        unsafe { SystemTimeToTzSpecificLocalTimeEx(Some(&self.0), &universal, &mut local) }
            .as_bool()
            .then(|| {
                clock_time::in_zone(
                    at,
                    Civil {
                        year: i32::from(local.wYear),
                        month: u32::from(local.wMonth),
                        day: u32::from(local.wDay),
                        hour: u32::from(local.wHour),
                        minute: u32::from(local.wMinute),
                        second: u32::from(local.wSecond),
                    },
                )
            })
            .flatten()
    }
}

fn entries() -> impl Iterator<Item = DYNAMIC_TIME_ZONE_INFORMATION> {
    (0..).map_while(|index| {
        let mut entry = DYNAMIC_TIME_ZONE_INFORMATION::default();
        // SAFETY: a writable structure of the type the function fills.
        let status = unsafe { EnumDynamicTimeZoneInformation(index, &mut entry) };
        // Any failure ends the list, so that it cannot go on for ever.
        (status == ERROR_SUCCESS as u32).then_some(entry)
    })
}

/// The name in the display language, else the one the installation wrote.
fn display_name(zone: &str) -> Option<String> {
    let path: Vec<u16> = format!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Time Zones\{zone}")
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let mut key = HKEY::default();
    // SAFETY: a NUL-terminated path and a writable handle, closed below.
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(path.as_ptr()),
            None,
            KEY_QUERY_VALUE as u32,
            &mut key,
        )
    };
    if opened != 0 {
        return None;
    }
    let mut buffer = [0u16; 256];
    let size = std::mem::size_of_val(&buffer) as u32;
    // SAFETY: `key` is open and `buffer` is writable for the size given.
    let localized = unsafe {
        RegLoadMUIStringW(
            key,
            w!("MUI_Display"),
            Some(PWSTR(buffer.as_mut_ptr())),
            size,
            None,
            0,
            None,
        )
    };
    let name = if localized == 0 {
        text(&buffer)
    } else {
        let mut bytes = size;
        // SAFETY: as above; the flag asks for a string.
        let plain = unsafe {
            RegGetValueW(
                key,
                None,
                w!("Display"),
                RRF_RT_REG_SZ as u32,
                None,
                Some(buffer.as_mut_ptr().cast()),
                Some(&mut bytes),
            )
        };
        (plain == 0).then(|| text(&buffer)).flatten()
    };
    // SAFETY: opened above and not used again.
    let _ = unsafe { RegCloseKey(key) };
    name
}

/// The text up to the first NUL; `None` when there is none.
fn text(units: &[u16]) -> Option<String> {
    let length = units.iter().position(|unit| *unit == 0)?;
    String::from_utf16(&units[..length])
        .ok()
        .filter(|text| !text.is_empty())
}

#[cfg(test)]
mod tests;
