//! "What's new" after an update: what to announce, and which page shows it.
//!
//! Portable value logic with no I/O. It compares versions stored in the preferences
//! with the two set here at release time, so it works the same however the app was
//! replaced: by the installer, a company's deployment tool, the managed launcher or
//! by hand. It does not use the update check, its consent, history or policy.
use crate::update_check::version;

// ---- set when releasing (docs/releasing.md) -----------------------------------
//
// Both name a version with its own "## Version X.Y.Z" entry on the What's new page
// (docs/whats-new.md). Leave them alone for a release with nothing to tell.

/// The latest version with changes worth listing: Settings shows a banner and the
/// clock menu an item until the user has seen them.
#[cfg(not(feature = "whats-new-test"))]
pub const NOTES_VERSION: &str = "0.6.0";
/// The latest version worth one Windows notification. Never newer than
/// [`NOTES_VERSION`].
#[cfg(not(feature = "whats-new-test"))]
pub const HIGHLIGHT_VERSION: &str = "0.6.0";

// --------------------------------------------------------------------------------

// The desktop checks need a build that has something to announce, whatever the
// versions above are. Only a debug build can have it, never a released one.
#[cfg(all(feature = "whats-new-test", not(debug_assertions)))]
compile_error!("whats-new-test is for debug builds of the desktop checks only");
#[cfg(feature = "whats-new-test")]
pub const NOTES_VERSION: &str = env!("CARGO_PKG_VERSION");
#[cfg(feature = "whats-new-test")]
pub const HIGHLIGHT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// The website's page of changes, one `## Version X.Y.Z` heading per entry.
pub const PAGE: &str = "https://tjorim.github.io/ElevenClock-rs/docs/whats-new/";

/// This build. The app and this crate share the workspace version.
pub const RELEASE: Release<'static> = Release {
    running: env!("CARGO_PKG_VERSION"),
    notes: NOTES_VERSION,
    highlight: HIGHLIGHT_VERSION,
};

/// The versions a build announces.
#[derive(Clone, Copy, Debug)]
pub struct Release<'a> {
    pub running: &'a str,
    pub notes: &'a str,
    pub highlight: &'a str,
}

/// What this PC's preferences know.
#[derive(Clone, Copy, Debug)]
pub struct Seen<'a> {
    /// The version whose changes the user has seen.
    pub last_seen: Option<&'a str>,
    /// The version the user was last notified about.
    pub last_notified: Option<&'a str>,
    /// False for a new installation: no first run was completed and no quiet start
    /// stored a version.
    pub used_before: bool,
    /// False when the preferences are damaged, unsupported or unreadable.
    pub loaded: bool,
}

/// The numbers of a version; suffixes do not count.
fn numbers(text: &str) -> Option<[u64; 3]> {
    version(text).map(|(numbers, _)| numbers)
}

impl Release<'_> {
    /// Whether `target` is in this build and newer than `stored`. Someone who skips
    /// versions therefore still hears of it. An absent stored value, as after an
    /// update from a version that did not store one, is older than everything; so is
    /// one that is not a version, which the next write then replaces.
    fn is_new(&self, target: &str, stored: Option<&str>) -> bool {
        let (Some(running), Some(target)) = (numbers(self.running), numbers(target)) else {
            return false;
        };
        target <= running
            && stored
                .and_then(numbers)
                .is_none_or(|stored| stored < target)
    }

    /// Whether to show the banner and the menu item.
    pub fn announces(&self, seen: &Seen) -> bool {
        seen.loaded && seen.used_before && self.is_new(self.notes, seen.last_seen)
    }

    /// Whether to show the Windows notification. Seeing the changes or having been
    /// notified ends it.
    pub fn notifies(&self, seen: &Seen) -> bool {
        seen.loaded
            && seen.used_before
            && self.is_new(self.highlight, seen.last_seen)
            && self.is_new(self.highlight, seen.last_notified)
    }

    /// The page to open: at the entry of the announced version, or at its top when
    /// this build has none. The site's heading anchors drop the dots:
    /// `## Version 0.6.0` is `#version-060`.
    pub fn page(&self) -> String {
        match (numbers(self.running), numbers(self.notes)) {
            (Some(running), Some([major, minor, patch])) if [major, minor, patch] <= running => {
                format!("{PAGE}#version-{major}{minor}{patch}")
            }
            _ => PAGE.to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release<'a>(running: &'a str, notes: &'a str, highlight: &'a str) -> Release<'a> {
        Release {
            running,
            notes,
            highlight,
        }
    }
    fn seen<'a>(last_seen: Option<&'a str>, last_notified: Option<&'a str>) -> Seen<'a> {
        Seen {
            last_seen,
            last_notified,
            used_before: true,
            loaded: true,
        }
    }

    #[test]
    fn the_real_versions_are_well_formed() {
        let notes = numbers(NOTES_VERSION).expect("NOTES_VERSION");
        let highlight = numbers(HIGHLIGHT_VERSION).expect("HIGHLIGHT_VERSION");
        assert!(highlight <= notes);
        for text in [NOTES_VERSION, HIGHLIGHT_VERSION] {
            assert_eq!(version(text).map(|(_, pre)| pre), Some(false));
            assert!(!text.contains('+'));
        }
        assert!(numbers(RELEASE.running).is_some());
    }

    #[test]
    fn a_version_newer_than_the_seen_one_and_in_this_build_is_announced() {
        let announced =
            |running, last| release(running, "0.6.0", "0.6.0").announces(&seen(Some(last), None));
        assert!(announced("0.6.0", "0.5.0"));
        // Versions skipped, and patches on top of the announced one.
        assert!(announced("0.8.2", "0.5.1"));
        assert!(announced("0.6.3", "0.5.0"));
        // Already seen: a patch update or the same version.
        assert!(!announced("0.6.1", "0.6.0"));
        assert!(!announced("0.6.0", "0.6.0"));
        // A downgrade.
        assert!(!announced("0.6.0", "0.7.0"));
        // The build is older than the announced version.
        assert!(!announced("0.5.9", "0.5.0"));
        // A patch can be worth announcing too.
        assert!(release("0.6.1", "0.6.1", "0.6.0").announces(&seen(Some("0.6.0"), None)));
    }

    #[test]
    fn a_completed_first_run_without_a_stored_version_is_older_than_everything() {
        let release = release("0.6.0", "0.6.0", "0.6.0");
        assert!(release.announces(&seen(None, None)));
        assert!(release.notifies(&seen(None, None)));
        // A new installation, and preferences that could not be loaded.
        for unknown in [
            Seen {
                used_before: false,
                ..seen(Some("0.5.0"), None)
            },
            Seen {
                loaded: false,
                ..seen(Some("0.5.0"), None)
            },
        ] {
            assert!(!release.announces(&unknown));
            assert!(!release.notifies(&unknown));
        }
    }

    #[test]
    fn a_notification_is_given_once_and_not_after_the_changes_were_seen() {
        let release = release("0.8.0", "0.8.0", "0.7.0");
        assert!(release.notifies(&seen(Some("0.5.0"), None)));
        assert!(release.notifies(&seen(Some("0.5.0"), Some("0.6.0"))));
        assert!(!release.notifies(&seen(Some("0.5.0"), Some("0.7.0"))));
        // Seen past the highlight: the newer notes are only listed.
        assert!(!release.notifies(&seen(Some("0.7.0"), None)));
        assert!(release.announces(&seen(Some("0.7.0"), None)));
        // A highlight this build does not have yet.
        assert!(!self::release("0.6.0", "0.6.0", "0.7.0").notifies(&seen(None, None)));
    }

    #[test]
    fn suffixes_and_text_that_is_no_version_are_harmless() {
        let release = release("0.6.0-rc.1+build.5", "0.6.0", "0.6.0");
        assert!(release.announces(&seen(Some("0.5.0"), None)));
        assert!(!release.announces(&seen(Some("0.6.0-rc.1"), None)));
        for stored in ["", "0.6", "v0.6.0", "new", "99999999999999999999.0.0"] {
            assert!(release.announces(&seen(Some(stored), None)), "{stored}");
        }
        assert!(!self::release("not a version", "0.6.0", "0.6.0").announces(&seen(None, None)));
    }

    #[test]
    fn the_page_opens_at_the_announced_entry_if_this_build_has_it() {
        let at = |anchor| format!("{PAGE}#{anchor}");
        assert_eq!(release("0.6.3", "0.6.0", "0.6.0").page(), at("version-060"));
        assert_eq!(
            release("0.10.1", "0.10.1", "0.9.0").page(),
            at("version-0101")
        );
        assert_eq!(
            release("1.0.0-rc.1", "1.0.0", "1.0.0").page(),
            at("version-100")
        );
        assert_eq!(release("0.5.0", "0.6.0", "0.6.0").page(), PAGE);
        assert_eq!(release("unknown", "0.6.0", "0.6.0").page(), PAGE);
    }
}
