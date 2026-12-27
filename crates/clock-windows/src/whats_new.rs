//! "What's new" after an update: whether to announce it, and which page shows it.
//!
//! Portable value logic with no I/O. It compares the running version with the one
//! stored in the preferences, so it works the same however the app was replaced:
//! by the installer, a company's deployment tool, the managed launcher or by hand.
//! It does not use the update check, its consent, history or policy.
use crate::update_check::version;

/// The version of this build. The app and this crate share the workspace version.
pub const RUNNING: &str = env!("CARGO_PKG_VERSION");

/// The website's page of changes, one `## Version X.Y.Z` heading per release.
pub const PAGE: &str = "https://tjorim.github.io/ElevenClock-rs/docs/whats-new/";

/// Whether to announce that the app was updated.
///
/// Only a newer major or minor version counts: a patch update says nothing, and so
/// does a downgrade. `last_seen` is absent after an update from a version that did
/// not store it, so a completed first run without it is an update; without a
/// completed first run this is a new installation. A stored value that is not a
/// version counts as absent, so that opening the notes replaces it. `loaded` is
/// false when the preferences are damaged, unsupported or unreadable.
pub fn announces(
    running: &str,
    last_seen: Option<&str>,
    first_run_completed: bool,
    loaded: bool,
) -> bool {
    let Some(([major, minor, _], _)) = version(running) else {
        return false;
    };
    loaded
        && first_run_completed
        && last_seen
            .and_then(version)
            .is_none_or(|([seen_major, seen_minor, _], _)| {
                (major, minor) > (seen_major, seen_minor)
            })
}

/// The page about `running`. It opens at the entry of the minor version (`X.Y.0`),
/// which lists what an update to it brought; patch entries stand above it. The
/// site's heading anchors drop the dots: `## Version 0.6.0` is `#version-060`.
pub fn page(running: &str) -> String {
    match version(running) {
        Some(([major, minor, _], _)) => format!("{PAGE}#version-{major}{minor}0"),
        None => PAGE.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_newer_major_or_minor_version_is_announced() {
        let announced = |running, seen| announces(running, Some(seen), true, true);
        assert!(announced("0.6.0", "0.5.0"));
        assert!(announced("1.0.0", "0.9.3"));
        assert!(announced("0.10.0", "0.9.0"));
        // Versions skipped, and a patch of the new minor version.
        assert!(announced("0.7.2", "0.5.1"));
        // A patch update.
        assert!(!announced("0.6.1", "0.6.0"));
        assert!(!announced("0.6.0", "0.6.0"));
        // A downgrade.
        assert!(!announced("0.6.0", "0.7.0"));
        assert!(!announced("0.6.0", "1.0.0"));
        assert!(!announced("0.6.0", "0.6.4"));
    }

    #[test]
    fn a_completed_first_run_without_a_stored_version_is_an_update() {
        assert!(announces("0.6.0", None, true, true));
        // A new installation.
        assert!(!announces("0.6.0", None, false, true));
        assert!(!announces("0.6.0", Some("0.5.0"), false, true));
        // Preferences that could not be loaded say nothing about what ran before.
        assert!(!announces("0.6.0", None, true, false));
        assert!(!announces("0.6.0", Some("0.5.0"), true, false));
    }

    #[test]
    fn suffixes_and_text_that_is_no_version_are_harmless() {
        assert!(announces("0.6.0-rc.1+build.5", Some("0.5.0"), true, true));
        assert!(!announces("0.6.0", Some("0.6.0-rc.1"), true, true));
        for stored in ["", "0.6", "v0.6.0", "new", "99999999999999999999.0.0"] {
            assert!(announces("0.6.0", Some(stored), true, true), "{stored}");
        }
        assert!(!announces("not a version", Some("0.5.0"), true, true));
        assert!(version(RUNNING).is_some(), "{RUNNING}");
    }

    #[test]
    fn the_page_opens_at_the_minor_versions_entry() {
        let at = |anchor| format!("{PAGE}#{anchor}");
        assert_eq!(page("0.6.0"), at("version-060"));
        assert_eq!(page("0.6.3"), at("version-060"));
        assert_eq!(page("0.10.0-rc.1"), at("version-0100"));
        assert_eq!(page("1.0.2+build"), at("version-100"));
        assert_eq!(page("unknown"), PAGE);
    }
}
