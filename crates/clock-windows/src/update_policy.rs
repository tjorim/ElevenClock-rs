//! The machine policies: the one that turns update checks off (ADR 0003) and the one
//! that turns off the notification about an update's changes.
//!
//! An administrator sets the `REG_DWORD` value `DisableUpdateChecks` under
//! `HKLM\Software\Policies\ElevenClock-rs`. The app only ever reads it. A missing key or
//! value, or `0`, leaves update checks as they are; everything else turns them off,
//! including a value of the wrong type and a policy that is there but cannot be read, so
//! a mistake never allows network traffic.
//!
//! The policy is separate from managed mode ([`crate::managed`]): it changes nothing but
//! update checks. `DisableWhatsNewNotification` follows the same rules and turns off only
//! the Windows notification after an update ([`crate::whats_new`]).

/// The registry's `REG_DWORD` type number.
const REG_DWORD: u32 = 4;

/// What the registry holds for the policy.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PolicyValue<'a> {
    /// The key or the value does not exist.
    Missing,
    /// A value of any type, with its raw bytes.
    Present { kind: u32, data: &'a [u8] },
    /// Reading failed for any other reason, for example access denied.
    Unreadable,
}

impl PolicyValue<'_> {
    pub fn disables(self) -> bool {
        match self {
            Self::Missing => false,
            Self::Present { kind, data } => kind != REG_DWORD || data != [0; 4],
            Self::Unreadable => true,
        }
    }
}

/// Whether the policy turns update checks off right now. Read again before every use:
/// nothing is cached, so a change needs no restart.
#[cfg(windows)]
pub fn disables_update_checks() -> bool {
    native::read(
        crate::bindings::HKEY_LOCAL_MACHINE,
        native::SUBKEY,
        native::VALUE,
    )
}

/// Whether the policy turns off the notification about an update's changes.
#[cfg(windows)]
pub fn disables_whats_new_notification() -> bool {
    native::read(
        crate::bindings::HKEY_LOCAL_MACHINE,
        native::SUBKEY,
        native::NOTIFICATION_VALUE,
    )
}

#[cfg(windows)]
mod native {
    use super::PolicyValue;
    use crate::bindings::{
        ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_PATH_NOT_FOUND, HKEY, RRF_NOEXPAND,
        RRF_RT_ANY, RegGetValueW,
    };
    use windows_core::{PCWSTR, w};

    pub(super) const SUBKEY: PCWSTR = w!(r"Software\Policies\ElevenClock-rs");
    pub(super) const VALUE: PCWSTR = w!("DisableUpdateChecks");
    pub(super) const NOTIFICATION_VALUE: PCWSTR = w!("DisableWhatsNewNotification");

    /// Reads one value and applies the policy rules to it.
    pub(super) fn read(root: HKEY, subkey: PCWSTR, value: PCWSTR) -> bool {
        let mut kind = 0u32;
        let mut data = [0u8; 4];
        let mut size = data.len() as u32;
        // SAFETY: NUL-terminated names and live out-parameters; `size` is the capacity of
        // `data`, so a larger value is reported as ERROR_MORE_DATA and never written.
        let status = unsafe {
            RegGetValueW(
                root,
                subkey,
                value,
                (RRF_RT_ANY | RRF_NOEXPAND) as u32,
                Some(&mut kind),
                Some(data.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        let found = match status {
            0 => PolicyValue::Present {
                kind,
                data: &data[..(size as usize).min(data.len())],
            },
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => PolicyValue::Missing,
            // Larger than a REG_DWORD, so not a valid policy value. Its bytes do not matter.
            ERROR_MORE_DATA => PolicyValue::Present { kind, data: &[] },
            _ => PolicyValue::Unreadable,
        };
        found.disables()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::bindings::{
            HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_SET_VALUE, REG_BINARY, REG_SZ, RegCloseKey,
            RegCreateKeyExW, RegDeleteTreeW, RegSetValueExW,
        };
        use crate::update_policy::REG_DWORD;
        use windows_core::HSTRING;

        /// A throwaway per-user key, removed when the test ends. The tests never write
        /// the machine policy itself.
        struct Scratch(HSTRING);
        impl Scratch {
            fn new() -> Self {
                let unique = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_nanos());
                Self(HSTRING::from(format!(
                    r"Software\ElevenClock-rs-tests\policy-{}-{unique}",
                    std::process::id()
                )))
            }
            fn put(&self, name: PCWSTR, kind: u32, data: &[u8]) {
                let mut key = HKEY::default();
                // SAFETY: creates the scratch key and sets one value from a live slice; the
                // handle is closed before the results are checked.
                let (created, set) = unsafe {
                    let created = RegCreateKeyExW(
                        HKEY_CURRENT_USER,
                        PCWSTR(self.0.as_ptr()),
                        None,
                        PCWSTR::null(),
                        0,
                        KEY_SET_VALUE as u32,
                        None,
                        &mut key,
                        None,
                    );
                    let set = RegSetValueExW(
                        key,
                        name,
                        None,
                        kind,
                        Some(data.as_ptr()),
                        data.len() as u32,
                    );
                    let _ = RegCloseKey(key);
                    (created, set)
                };
                assert_eq!((created, set), (0, 0));
            }
            fn disabled(&self) -> bool {
                read(HKEY_CURRENT_USER, PCWSTR(self.0.as_ptr()), VALUE)
            }
        }
        impl Drop for Scratch {
            fn drop(&mut self) {
                // SAFETY: deletes only the scratch tree created by this test.
                unsafe {
                    let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(self.0.as_ptr()));
                }
            }
        }

        #[test]
        fn real_registry_values_follow_the_policy_rules() {
            let scratch = Scratch::new();
            assert!(!scratch.disabled(), "a missing key is no policy");
            scratch.put(w!("SomethingElse"), REG_DWORD, &1u32.to_le_bytes());
            assert!(!scratch.disabled(), "a missing value is no policy");
            for (kind, data, disabled) in [
                (REG_DWORD, &0u32.to_le_bytes()[..], false),
                (REG_DWORD, &1u32.to_le_bytes()[..], true),
                (REG_DWORD, &2u32.to_le_bytes()[..], true),
                (REG_DWORD, &[][..], true),
                (REG_DWORD, &[0; 8][..], true),
                // "0" as text: short enough to fit, but the wrong type.
                (REG_SZ, &[b'0', 0, 0, 0][..], true),
                (REG_SZ, &[b'0', 0, b'0', 0, b'0', 0, 0, 0][..], true),
                (REG_SZ, &[][..], true),
                (REG_BINARY, &[0; 4][..], true),
                (REG_DWORD, &0u32.to_le_bytes()[..], false),
            ] {
                scratch.put(VALUE, kind, data);
                assert_eq!(scratch.disabled(), disabled, "type {kind}, {data:?}");
            }
        }

        #[test]
        fn an_unreadable_key_disables_update_checks() {
            // Only the SYSTEM account may open this key, elevated or not.
            assert!(read(HKEY_LOCAL_MACHINE, w!("SECURITY"), VALUE));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn present(kind: u32, data: &[u8]) -> bool {
        PolicyValue::Present { kind, data }.disables()
    }

    #[test]
    fn only_a_missing_or_zero_dword_allows_update_checks() {
        assert!(!PolicyValue::Missing.disables());
        assert!(!present(REG_DWORD, &0u32.to_le_bytes()));
        for number in [1, 2, 256, 1 << 31, u32::MAX] {
            assert!(present(REG_DWORD, &number.to_le_bytes()), "{number}");
        }
    }

    #[test]
    fn mistyped_and_unreadable_policies_disable_update_checks() {
        // None, text, expandable text, binary, big-endian number, 64-bit number.
        for kind in [0, 1, 2, 3, 5, 11] {
            assert!(present(kind, &[0; 4]), "type {kind}");
            assert!(present(kind, &[]), "type {kind}");
        }
        assert!(present(REG_DWORD, &[]));
        assert!(present(REG_DWORD, &[0; 3]));
        assert!(present(REG_DWORD, &[0; 8]));
        assert!(PolicyValue::Unreadable.disables());
    }
}
