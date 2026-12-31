//! Private per-user persistence. No configuration path or file schema is a user API.
use crate::whats_new;
use clock_core::{
    CLOCK_THEME, CalendarOptions, CalendarSpacing, CalendarTheme, CalendarView, ClickAction,
    ClockLocation, FontColor, Monitors, Preferences, PreferencesError, TOOLTIP_FORMAT,
    TextAlignment, TextStyle, ValidatedPreferences, is_clock_theme,
};
use serde::{Deserialize, Serialize};
use std::{
    fmt,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

const VERSION: u64 = 14;
const MAX_BYTES: u64 = 64 * 1024;
static SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
pub enum StoreError {
    Io(io::Error),
    DamagedData,
    InvalidPreferences(PreferencesError),
    UnsupportedVersion(u64),
    RecoveryRequired,
}
impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(_) => f.write_str("Preferences could not be read or saved. Your previous settings are preserved. Try again."),
            Self::DamagedData => f.write_str("Saved preferences are damaged. Defaults are in use. Settings can preserve the damaged data and save a new selection."),
            Self::InvalidPreferences(e) => write!(f, "Preferences are invalid: {e}"),
            Self::UnsupportedVersion(_) => f.write_str("Saved preferences use an unsupported version. Defaults are in use; saving is disabled. Use a compatible app version."),
            Self::RecoveryRequired => f.write_str("Confirm recovery in Settings before replacing damaged preferences."),
        }
    }
}
impl std::error::Error for StoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::InvalidPreferences(e) => Some(e),
            _ => None,
        }
    }
}
impl StoreError {
    /// What to write to the log: the underlying I/O kind and OS code, never a path
    /// (the user-facing text is a fixed sentence and hides the cause).
    pub fn log_text(&self) -> String {
        match self {
            Self::Io(error) => match error.raw_os_error() {
                Some(code) => format!("storage error {:?} (os error {code})", error.kind()),
                None => format!("storage error {:?}", error.kind()),
            },
            Self::DamagedData => "saved preferences are damaged".to_owned(),
            Self::InvalidPreferences(_) => "preferences are invalid".to_owned(),
            Self::UnsupportedVersion(version) => {
                format!("saved preferences use unsupported version {version}")
            }
            Self::RecoveryRequired => "recovery of damaged preferences not confirmed".to_owned(),
        }
    }
}
impl From<io::Error> for StoreError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// Internal application state, separate from editable preferences and OS startup state.
#[derive(Clone, Debug)]
pub struct StoredPreferences {
    preferences: ValidatedPreferences,
    first_run_completed: bool,
    updates: UpdateHistory,
    template_links_declined: bool,
    /// The version whose changes the user has seen; see [`crate::whats_new`].
    last_seen_version: Option<String>,
    /// The version the user was last notified about.
    last_notified_notes_version: Option<String>,
    needs_migration: bool,
}
impl Default for StoredPreferences {
    fn default() -> Self {
        Self {
            preferences: Preferences::default()
                .validate()
                .expect("built-in defaults are valid"),
            first_run_completed: false,
            updates: UpdateHistory::default(),
            template_links_declined: false,
            last_seen_version: None,
            last_notified_notes_version: None,
            needs_migration: false,
        }
    }
}
/// Bounded private update state; timestamps are UTC epoch seconds.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateHistory {
    pub last_update_check: Option<u64>,
    pub last_notified_version: Option<String>,
    pub backoff_until: u64,
}
/// Safe storage boundary. Implementations must leave prior data intact on failed save.
/// Missing storage returns defaults. Recovery preserves the unreadable original.
pub trait PreferencesStore {
    fn load(&self) -> Result<StoredPreferences, StoreError>;
    fn save(&mut self, value: &StoredPreferences) -> Result<(), StoreError>;
    fn preserve_for_recovery(&mut self) -> Result<(), StoreError>;
}
/// Settings owns a draft; only a successfully persisted value becomes active.
pub struct PreferenceSession<S> {
    store: S,
    active: StoredPreferences,
    load_error: Option<StoreError>,
    /// Kept when it could not be saved, so the question is not repeated in this run.
    declined_unsaved: bool,
    /// The notes were opened in this run, saved or not.
    notes_opened: Option<String>,
    /// The version notified about in this run, saved or not.
    notified: Option<String>,
}
impl<S: PreferencesStore> PreferenceSession<S> {
    pub fn open(mut store: S) -> Self {
        let (active, load_error) = match store.load() {
            Ok(mut value) => {
                let error = if value.needs_migration {
                    store.save(&value).err()
                } else {
                    None
                };
                if error.is_none() {
                    value.needs_migration = false;
                }
                (value, error)
            }
            Err(e) => (StoredPreferences::default(), Some(e)),
        };
        Self {
            store,
            active,
            load_error,
            declined_unsaved: false,
            notes_opened: None,
            notified: None,
        }
    }
    pub fn update_history(&self) -> &UpdateHistory {
        &self.active.updates
    }
    /// Shares the Settings commit boundary; never publishes a failed write.
    pub fn save_update_history(&mut self, updates: UpdateHistory) -> Result<(), StoreError> {
        if self.load_error.is_some() {
            return Err(StoreError::RecoveryRequired);
        }
        if !valid_update_history(&updates) {
            return Err(StoreError::DamagedData);
        }
        let mut next = self.active.clone();
        next.updates = updates;
        self.store.save(&next)?;
        self.active = next;
        Ok(())
    }
    /// The user answered No to turning template links on.
    pub fn template_links_declined(&self) -> bool {
        self.declined_unsaved || self.active.template_links_declined
    }
    /// Remember that answer. Saves the committed preferences with it, so an unsaved
    /// draft is neither applied nor lost; nothing is written while saving is blocked.
    pub fn decline_template_links(&mut self) -> Result<(), StoreError> {
        self.declined_unsaved = true;
        if self.load_error.is_some() {
            return Err(StoreError::RecoveryRequired);
        }
        let mut next = self.active.clone();
        next.template_links_declined = true;
        self.store.save(&next)?;
        self.active = next;
        Ok(())
    }
    /// What [`whats_new::Release`] decides on.
    fn seen(&self) -> whats_new::Seen<'_> {
        whats_new::Seen {
            last_seen: self
                .notes_opened
                .as_deref()
                .or(self.active.last_seen_version.as_deref()),
            last_notified: self
                .notified
                .as_deref()
                .or(self.active.last_notified_notes_version.as_deref()),
            used_before: self.active.first_run_completed || self.active.last_seen_version.is_some(),
            loaded: self.load_error.is_none(),
        }
    }
    /// A start without a window, where the first run may never happen: store the
    /// running version once, so that later updates are announced to this user too.
    pub fn quiet_start(&mut self, release: &whats_new::Release) -> Result<(), StoreError> {
        if self.load_error.is_some() || self.seen().used_before {
            return Ok(());
        }
        let mut next = self.active.clone();
        next.last_seen_version = Some(release.running.to_owned());
        self.store.save(&next)?;
        self.active = next;
        Ok(())
    }
    /// Whether to show the banner and the menu item of an update.
    pub fn announces_update(&self, release: &whats_new::Release) -> bool {
        release.announces(&self.seen())
    }
    /// Whether to show the Windows notification of an update.
    pub fn notifies_update(&self, release: &whats_new::Release) -> bool {
        release.notifies(&self.seen())
    }
    /// The changes were opened or dismissed. Only when something was announced is
    /// the running version stored, so that other updates write nothing and a
    /// downgrade leaves the value alone. It ends for this run even when saving fails.
    pub fn release_notes_seen(&mut self, release: &whats_new::Release) -> Result<(), StoreError> {
        let unnotified = whats_new::Seen {
            last_notified: None,
            ..self.seen()
        };
        if !release.announces(&unnotified) && !release.notifies(&unnotified) {
            return Ok(());
        }
        self.notes_opened = Some(release.running.to_owned());
        let mut next = self.active.clone();
        next.last_seen_version = self.notes_opened.clone();
        self.store.save(&next)?;
        self.active = next;
        Ok(())
    }
    /// The notification was shown. It is not repeated, also when saving fails.
    pub fn update_notified(&mut self, release: &whats_new::Release) -> Result<(), StoreError> {
        if !self.notifies_update(release) {
            return Ok(());
        }
        self.notified = Some(release.highlight.to_owned());
        let mut next = self.active.clone();
        next.last_notified_notes_version = self.notified.clone();
        self.store.save(&next)?;
        self.active = next;
        Ok(())
    }
    pub fn active(&self) -> &ValidatedPreferences {
        &self.active.preferences
    }
    pub fn load_error(&self) -> Option<&StoreError> {
        self.load_error.as_ref()
    }
    pub fn first_run_completed(&self) -> bool {
        self.active.first_run_completed
    }
    /// Reset never writes, applies, or changes first-run completion.
    pub fn reset_draft(&self) -> Preferences {
        Preferences::default()
    }
    pub fn apply(&mut self, draft: Preferences) -> Result<(), StoreError> {
        self.commit(draft, self.active.first_run_completed, false)
    }
    /// Explicit Settings recovery preserves the original before saving. Newer versions
    /// cannot be recovered by this app, even through this action.
    pub fn recover(&mut self, draft: Preferences) -> Result<(), StoreError> {
        self.commit(draft, self.active.first_run_completed, true)
    }
    /// Called internally by onboarding after its successful completion.
    pub fn complete_first_run(&mut self) -> Result<(), StoreError> {
        self.commit(self.active.preferences.draft(), true, false)
    }
    fn commit(
        &mut self,
        draft: Preferences,
        first_run_completed: bool,
        recover: bool,
    ) -> Result<(), StoreError> {
        let preferences = draft.validate().map_err(StoreError::InvalidPreferences)?;
        if let Some(StoreError::UnsupportedVersion(v)) = self.load_error {
            return Err(StoreError::UnsupportedVersion(v));
        }
        if self.load_error.is_some() {
            if !recover {
                return Err(StoreError::RecoveryRequired);
            }
            self.store.preserve_for_recovery()?;
        }
        let next = StoredPreferences {
            preferences,
            first_run_completed,
            updates: self.active.updates.clone(),
            template_links_declined: self.template_links_declined(),
            // A new installation starts at the version it was set up with, unless
            // quiet starts came before.
            last_seen_version: self
                .notes_opened
                .clone()
                .or_else(|| self.active.last_seen_version.clone())
                .or_else(|| {
                    (first_run_completed && !self.active.first_run_completed)
                        .then(|| whats_new::RELEASE.running.to_owned())
                }),
            last_notified_notes_version: self
                .notified
                .clone()
                .or_else(|| self.active.last_notified_notes_version.clone()),
            needs_migration: false,
        };
        self.store.save(&next)?;
        self.active = next;
        self.load_error = None;
        Ok(())
    }
}

#[derive(Default)]
pub struct MemoryPreferencesStore {
    value: Option<StoredPreferences>,
}
impl MemoryPreferencesStore {
    /// What an installation holds that was used before this version: the first
    /// run is done, and no version's changes were seen. For development
    /// examples and tests of the update announcement.
    pub fn used_before() -> Self {
        Self {
            value: Some(StoredPreferences {
                first_run_completed: true,
                ..StoredPreferences::default()
            }),
        }
    }
}
impl PreferencesStore for MemoryPreferencesStore {
    fn load(&self) -> Result<StoredPreferences, StoreError> {
        Ok(self.value.clone().unwrap_or_default())
    }
    fn save(&mut self, value: &StoredPreferences) -> Result<(), StoreError> {
        self.value = Some(value.clone());
        Ok(())
    }
    fn preserve_for_recovery(&mut self) -> Result<(), StoreError> {
        Ok(())
    }
}

/// Stand-in when the per-user data folder cannot be resolved. The clock still runs
/// with defaults; Settings can show them, but every save fails visibly instead of
/// appearing to succeed and being lost at the next start.
pub struct UnavailableStore;
impl PreferencesStore for UnavailableStore {
    fn load(&self) -> Result<StoredPreferences, StoreError> {
        Ok(StoredPreferences::default())
    }
    fn save(&mut self, _: &StoredPreferences) -> Result<(), StoreError> {
        Err(StoreError::Io(io::Error::other("data folder unavailable")))
    }
    fn preserve_for_recovery(&mut self) -> Result<(), StoreError> {
        Err(StoreError::Io(io::Error::other("data folder unavailable")))
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    version: u64,
    format: String,
    monitors: String,
    font_size_pt: i64,
    theme: String,
    first_run_completed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    update_check_enabled: Option<bool>,
    /// Phase 5b: the notification-area cover opt-in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cover_notifications: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    updates: Option<UpdateHistory>,
    // Version 3 additions. Defaulted so version 1/2 files still load; a version
    // 3 file must carry them explicitly (checked in `decode`).
    #[serde(default)]
    bold: bool,
    #[serde(default)]
    italic: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    font_color: Option<[u8; 3]>,
    // Version 4 addition: the user's font family override; absent means the
    // system font. Optional in every version, so no presence check is needed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    font_family: Option<String>,
    // Version 5 addition: the left-click launch path; absent means the calendar
    // action. Optional in every version, so no presence check is needed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    click_action: Option<String>,
    // Version 7 addition: "left" or "right"; absent means centred.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text_alignment: Option<String>,
    // Version 8: extra clock width and horizontal offset in 96-DPI pixels.
    // Absent means 0, the native clock slot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    extra_width_dip: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    x_offset_dip: Option<i16>,
    // Version 9: place the visible clock on the left of the taskbar. Absent
    // means the overlay stays over the Windows clock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    clock_on_left: Option<bool>,
    // Version 10: cover the Windows clock, used when the custom clock is on the
    // left of the taskbar. Version 10 stored it only when off; since version 11
    // it is always stored (checked in `decode`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cover_windows_clock: Option<bool>,
    // Version 12: placement. All absent in the default placement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    second_clock: Option<bool>,
    // "top" or "bottom"; absent means the taskbar's row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    location: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    y_offset_dip: Option<i16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pin_to_desktop: Option<bool>,
    // Version 13: a click opens the app's own calendar. Stored only when chosen,
    // and never together with `click_action`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    app_calendar: Option<bool>,
    // Version 14: the calendar's theme; absent means it follows Windows. Read
    // as any value, so that a name this version cannot use, or something that is
    // no name at all, costs only the theme and not the other preferences.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    calendar_theme: Option<serde_json::Value>,
    // Version 14: the clock's background; absent means it follows the theme.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    background_color: Option<[u8; 3]>,
    // Also version 14: the calendar's layout. All absent in the default one.
    // "compact" or "large"; read like the theme, so that anything else costs only
    // the spacing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    calendar_spacing: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    calendar_hide_today: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    calendar_hide_selected_day: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    calendar_hide_week_numbers: Option<bool>,
    // "continuous", "stacked" or "side_by_side"; read like the spacing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    calendar_view: Option<serde_json::Value>,
    // Also version 14: day and month names follow the Windows regional format.
    // Stored only when so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    windows_date_names: Option<bool>,
    // Also version 14: no tooltip on the clock. Stored only when off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tooltip: Option<bool>,
    // Also version 14: stored only when it is not the full date.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tooltip_format: Option<String>,
    // Also version 14: the Windows key name of the second time zone. Stored
    // only when one was chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    second_time_zone: Option<String>,
    // Also version 14: the user declined template links. Stored only when so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    template_links_declined: Option<bool>,
    // Also version 14: the version whose changes the user has seen. Read as any
    // value, so that anything else than text costs only this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_seen_version: Option<serde_json::Value>,
    // Also version 14: the version the user was notified about; read like the last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_notified_notes_version: Option<serde_json::Value>,
}
/// What `decode` accepts; saving anything else would be rejected on the next load.
fn valid_update_history(updates: &UpdateHistory) -> bool {
    updates.last_notified_version.as_ref().is_none_or(|v| {
        v.len() <= 256 && crate::update_check::version(v).is_some_and(|(_, pre)| !pre)
    })
}
fn decode(bytes: &[u8]) -> Result<StoredPreferences, StoreError> {
    // Read the version before decoding this version's fields, including when a newer
    // writer changed the entire payload shape. Never rewrite an unsupported version.
    let raw: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| StoreError::DamagedData)?;
    let version = raw
        .get("version")
        .and_then(|v| v.as_u64())
        .ok_or(StoreError::DamagedData)?;
    if !(1..=VERSION).contains(&version) {
        return Err(StoreError::UnsupportedVersion(version));
    }
    let doc: Document = serde_json::from_slice(bytes).map_err(|_| StoreError::DamagedData)?;
    if (version == 1 && (raw.get("update_check_enabled").is_some() || raw.get("updates").is_some()))
        || (version == 2 && (doc.update_check_enabled.is_none() || doc.updates.is_none()))
        || (version >= 3 && (raw.get("bold").is_none() || raw.get("italic").is_none()))
        || (version >= 11 && doc.cover_windows_clock.is_none())
        // Two click actions at once: neither can be trusted.
        || (doc.app_calendar == Some(true) && doc.click_action.is_some())
        || doc
            .updates
            .as_ref()
            .is_some_and(|u| !valid_update_history(u))
    {
        return Err(StoreError::DamagedData);
    }
    let preferences = (|| {
        // Older versions offered a choice. Every name still loads, and the clock
        // matches the taskbar.
        if !is_clock_theme(&doc.theme) {
            return Err(PreferencesError::InvalidTheme(doc.theme));
        }
        Preferences {
            format: doc.format,
            monitors: doc.monitors.parse::<Monitors>()?,
            font_size_pt: u8::try_from(doc.font_size_pt)
                .map_err(|_| PreferencesError::FontSizeOutOfRange(doc.font_size_pt))?,
            update_check_enabled: doc.update_check_enabled.unwrap_or(false),
            cover_notifications: doc.cover_notifications.unwrap_or(false),
            font_color: doc.font_color.map(|[r, g, b]| FontColor::new(r, g, b)),
            background_color: doc
                .background_color
                .map(|[r, g, b]| FontColor::new(r, g, b)),
            text_style: TextStyle {
                bold: doc.bold,
                italic: doc.italic,
                alignment: doc
                    .text_alignment
                    .as_deref()
                    .map(str::parse::<TextAlignment>)
                    .transpose()?
                    .unwrap_or_default(),
            },
            font_family: doc.font_family,
            click_action: match doc.click_action {
                Some(path) => ClickAction::Launch(path),
                None if doc.app_calendar == Some(true) => ClickAction::AppCalendar,
                None => ClickAction::Calendar,
            },
            calendar_theme: doc
                .calendar_theme
                .as_ref()
                .and_then(serde_json::Value::as_str)
                .and_then(CalendarTheme::from_stored)
                .unwrap_or_default(),
            calendar_options: CalendarOptions {
                spacing: doc
                    .calendar_spacing
                    .as_ref()
                    .and_then(serde_json::Value::as_str)
                    .and_then(CalendarSpacing::from_stored)
                    .unwrap_or_default(),
                hide_today: doc.calendar_hide_today.unwrap_or(false),
                hide_selected_day: doc.calendar_hide_selected_day.unwrap_or(false),
                hide_week_numbers: doc.calendar_hide_week_numbers.unwrap_or(false),
                view: doc
                    .calendar_view
                    .as_ref()
                    .and_then(serde_json::Value::as_str)
                    .and_then(CalendarView::from_stored)
                    .unwrap_or_default(),
            },
            extra_width_dip: doc.extra_width_dip.unwrap_or(0),
            x_offset_dip: doc.x_offset_dip.unwrap_or(0),
            clock_on_left: doc.clock_on_left.unwrap_or(false),
            // Before version 11, covering was on unless stored as off. A clock
            // already on the left keeps that look; in the normal position the
            // option had no effect, so it takes the new default.
            cover_windows_clock: doc
                .cover_windows_clock
                .unwrap_or(doc.clock_on_left.unwrap_or(false)),
            second_clock: doc.second_clock.unwrap_or(false),
            location: doc
                .location
                .as_deref()
                .map(str::parse::<ClockLocation>)
                .transpose()?
                .unwrap_or_default(),
            y_offset_dip: doc.y_offset_dip.unwrap_or(0),
            pin_to_desktop: doc.pin_to_desktop.unwrap_or(false),
            windows_date_names: doc.windows_date_names.unwrap_or(false),
            tooltip: doc.tooltip.unwrap_or(true),
            tooltip_format: doc.tooltip_format.unwrap_or_else(|| TOOLTIP_FORMAT.into()),
            second_zone: doc.second_time_zone,
        }
        .validate()
    })()
    .map_err(StoreError::InvalidPreferences)?;
    Ok(StoredPreferences {
        preferences,
        first_run_completed: doc.first_run_completed,
        updates: doc.updates.unwrap_or_default(),
        template_links_declined: doc.template_links_declined.unwrap_or(false),
        last_seen_version: doc
            .last_seen_version
            .as_ref()
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
        last_notified_notes_version: doc
            .last_notified_notes_version
            .as_ref()
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
        needs_migration: version != VERSION,
    })
}
fn encode(value: &StoredPreferences) -> Result<Vec<u8>, StoreError> {
    let p = &value.preferences;
    serde_json::to_vec(&Document {
        version: VERSION,
        format: p.format_source().into(),
        monitors: match p.monitors() {
            Monitors::Primary => "primary",
            Monitors::All => "all",
        }
        .into(),
        font_size_pt: i64::from(p.font_size_pt()),
        theme: CLOCK_THEME.into(),
        first_run_completed: value.first_run_completed,
        update_check_enabled: Some(p.update_check_enabled()),
        cover_notifications: Some(p.cover_notifications()),
        updates: Some(value.updates.clone()),
        bold: p.text_style().bold,
        italic: p.text_style().italic,
        text_alignment: match p.text_style().alignment {
            TextAlignment::Left => Some("left".into()),
            TextAlignment::Center => None,
            TextAlignment::Right => Some("right".into()),
        },
        font_color: p.font_color().map(|color| [color.r, color.g, color.b]),
        background_color: p
            .background_color()
            .map(|color| [color.r, color.g, color.b]),
        font_family: p.font_family().map(str::to_owned),
        click_action: match p.click_action() {
            ClickAction::Calendar | ClickAction::AppCalendar => None,
            ClickAction::Launch(path) => Some(path.clone()),
        },
        extra_width_dip: (p.extra_width_dip() != 0).then_some(p.extra_width_dip()),
        x_offset_dip: (p.x_offset_dip() != 0).then_some(p.x_offset_dip()),
        clock_on_left: p.clock_on_left().then_some(true),
        cover_windows_clock: Some(p.cover_windows_clock()),
        second_clock: p.second_clock().then_some(true),
        location: match p.location() {
            ClockLocation::Taskbar => None,
            ClockLocation::ScreenTop => Some("top".into()),
            ClockLocation::ScreenBottom => Some("bottom".into()),
        },
        y_offset_dip: (p.y_offset_dip() != 0).then_some(p.y_offset_dip()),
        pin_to_desktop: p.pin_to_desktop().then_some(true),
        windows_date_names: p.windows_date_names().then_some(true),
        tooltip: p.tooltip().is_none().then_some(false),
        tooltip_format: (p.tooltip_format_source() != TOOLTIP_FORMAT)
            .then(|| p.tooltip_format_source().to_owned()),
        second_time_zone: p.second_zone().map(Into::into),
        app_calendar: (*p.click_action() == ClickAction::AppCalendar).then_some(true),
        calendar_theme: p.calendar_theme().stored().map(Into::into),
        calendar_spacing: p.calendar_options().spacing.stored().map(Into::into),
        calendar_hide_today: p.calendar_options().hide_today.then_some(true),
        calendar_hide_selected_day: p.calendar_options().hide_selected_day.then_some(true),
        calendar_hide_week_numbers: p.calendar_options().hide_week_numbers.then_some(true),
        calendar_view: p.calendar_options().view.stored().map(Into::into),
        template_links_declined: value.template_links_declined.then_some(true),
        last_seen_version: value.last_seen_version.clone().map(Into::into),
        last_notified_notes_version: value.last_notified_notes_version.clone().map(Into::into),
    })
    .map_err(|_| StoreError::DamagedData)
}

/// Production constructor uses Known Folders, never HOME or a path override.
pub struct LocalPreferencesStore {
    path: PathBuf,
    recovery_save_allowed: bool,
}
/// Known Folder LocalAppData (`%LOCALAPPDATA%`), never HOME or a path override.
#[cfg(windows)]
pub fn local_app_data() -> io::Result<PathBuf> {
    use crate::bindings::{
        CoTaskMemFree, FOLDERID_LocalAppData, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
    };
    // SAFETY: API allocates a NUL-terminated path. Copy it before freeing with
    // CoTaskMemFree on every path; no native pointer escapes this function.
    let mut folder = windows_core::PWSTR::null();
    let status = unsafe {
        SHGetKnownFolderPath(
            &FOLDERID_LocalAppData,
            KF_FLAG_DEFAULT as u32,
            None,
            &mut folder,
        )
    };
    if let Err(error) = status.ok() {
        // The buffer is freed whether or not the call succeeded.
        unsafe { CoTaskMemFree(folder.0.cast()) };
        return Err(io::Error::other(error));
    }
    let wide = unsafe { folder.as_wide() };
    use std::os::windows::ffi::OsStringExt;
    let path = PathBuf::from(std::ffi::OsString::from_wide(wide));
    unsafe { CoTaskMemFree(folder.0.cast()) };
    Ok(path)
}

/// The app-owned per-user data folder below Known Folder LocalAppData. Preferences
/// and the bounded logs both live here; never HOME or a path override.
#[cfg(windows)]
pub fn app_data_dir() -> io::Result<PathBuf> {
    Ok(local_app_data()?.join("ElevenClock-rs"))
}

#[cfg(windows)]
impl LocalPreferencesStore {
    pub fn new() -> Result<Self, StoreError> {
        Ok(Self {
            path: app_data_dir()?.join("preferences.dat"),
            recovery_save_allowed: false,
        })
    }
}
#[cfg(windows)]
impl LocalPreferencesStore {
    /// Housekeeping for the primary instance at start; see [`sweep_data_folder`].
    pub fn sweep_stale_files(&self) -> usize {
        self.path.parent().map_or(0, |folder| {
            sweep_data_folder(folder, std::time::SystemTime::now())
        })
    }
}
impl LocalPreferencesStore {
    /// Read only the committed clock format for explicitly enabled managed
    /// inventory. Missing preferences mean the built-in default; errors propagate
    /// so inventory does not mistake damaged/unreadable data for a chosen default.
    /// This never saves, migrates or recovers the preference file.
    pub fn saved_clock_format(&self) -> Result<String, StoreError> {
        self.load()
            .map(|stored| stored.preferences.format_source().to_owned())
    }
}

impl PreferencesStore for LocalPreferencesStore {
    fn load(&self) -> Result<StoredPreferences, StoreError> {
        let file = match File::open(&self.path) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(StoredPreferences::default());
            }
            Err(e) => return Err(e.into()),
        };
        let mut bytes = Vec::new();
        file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(StoreError::DamagedData);
        }
        decode(&bytes)
    }
    fn save(&mut self, value: &StoredPreferences) -> Result<(), StoreError> {
        // Also guard direct trait callers, rather than relying only on a session.
        let migration_required = match self.load() {
            Err(StoreError::UnsupportedVersion(v)) => {
                return Err(StoreError::UnsupportedVersion(v));
            }
            Err(StoreError::DamagedData | StoreError::InvalidPreferences(_))
                if self.recovery_save_allowed =>
            {
                false
            }
            Err(e) => return Err(e),
            Ok(value) => value.needs_migration,
        };
        if migration_required {
            self.preserve_for_recovery()?;
        }
        self.recovery_save_allowed = false;
        self.write(value, || Ok(()))
    }
    fn preserve_for_recovery(&mut self) -> Result<(), StoreError> {
        // Copy first; the original remains in place until a successful atomic save.
        // Recovery permission is private to this store and scoped to the next save.
        if let Err(StoreError::UnsupportedVersion(v)) = self.load() {
            return Err(StoreError::UnsupportedVersion(v));
        }
        let mut source = File::open(&self.path)?;
        let (path, mut backup) = unique_file(&self.path, "preserved")?;
        let result = (|| {
            io::copy(&mut source, &mut backup)?;
            backup.sync_all()
        })();
        drop(backup);
        if let Err(e) = result {
            let _ = fs::remove_file(path);
            return Err(e.into());
        }
        self.recovery_save_allowed = true;
        Ok(())
    }
}

struct PendingFile(PathBuf);
impl Drop for PendingFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
/// A `.preserved` copy is kept for the user to recover from; only this many of the
/// newest ones are retained.
pub const KEEP_PRESERVED: usize = 3;
/// A temporary file lives for milliseconds. One this old belongs to a killed process.
const STALE_TEMPORARY: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// `preferences.<pid>.<n>.<suffix>`, exactly as `unique_file` names them.
fn owned_file(name: &str, suffix: &str) -> bool {
    use crate::sweep::digits;
    name.strip_prefix("preferences.")
        .and_then(|rest| rest.strip_suffix(suffix))
        .and_then(|rest| rest.split_once('.'))
        .is_some_and(|(pid, n)| digits(pid) && digits(n))
}

/// Remove stale `preferences.<pid>.<n>.tmp` files and all but the newest
/// [`KEEP_PRESERVED`] `.preserved` copies from the app data folder. Returns how many
/// files were removed.
pub fn sweep_data_folder(directory: &Path, now: std::time::SystemTime) -> usize {
    crate::sweep::remove_older_than(
        directory,
        &|name| owned_file(name, ".tmp"),
        now,
        STALE_TEMPORARY,
    ) + crate::sweep::keep_newest(
        directory,
        &|name| owned_file(name, ".preserved"),
        KEEP_PRESERVED,
    )
}

fn unique_file(target: &Path, suffix: &str) -> io::Result<(PathBuf, File)> {
    let parent = target
        .parent()
        .ok_or_else(|| io::Error::other("missing store directory"))?;
    for _ in 0..100 {
        let n = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!("preferences.{}.{n}.{suffix}", std::process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other(
        "could not allocate temporary preference file",
    ))
}
impl LocalPreferencesStore {
    fn write(
        &self,
        value: &StoredPreferences,
        before_replace: impl FnOnce() -> io::Result<()>,
    ) -> Result<(), StoreError> {
        let bytes = encode(value)?;
        let parent = self
            .path
            .parent()
            .ok_or_else(|| io::Error::other("missing store directory"))?;
        fs::create_dir_all(parent)?;
        let (path, mut file) = unique_file(&self.path, "tmp")?;
        let pending = PendingFile(path);
        let written = (|| {
            file.write_all(&bytes)?;
            file.sync_all()
        })();
        // Close before Windows move/replacement; no handle remains open at commit.
        drop(file);
        written?;
        before_replace()?;
        replace(&pending.0, &self.path)?;
        Ok(())
    }
    #[cfg(test)]
    fn temporary(path: PathBuf) -> Self {
        Self {
            path,
            recovery_save_allowed: false,
        }
    }
}
/// Replace `target` with `source` (same volume) without ever leaving `target` missing
/// or half written: `MoveFileExW(REPLACE_EXISTING | WRITE_THROUGH)` on Windows. While
/// another program, such as a virus scanner, has a file open it tries again for about
/// 200 ms, then reports the failure.
#[cfg(windows)]
pub fn replace(source: &Path, target: &Path) -> io::Result<()> {
    const RETRIES: u32 = 10;
    const PAUSE: std::time::Duration = std::time::Duration::from_millis(20);
    // HRESULTs of ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION and ERROR_LOCK_VIOLATION.
    const IN_USE: [u32; 3] = [0x8007_0005, 0x8007_0020, 0x8007_0021];
    let mut retries = 0;
    loop {
        match move_over(source, target) {
            Err(error) if retries < RETRIES && IN_USE.contains(&(error.code().0 as u32)) => {
                retries += 1;
                std::thread::sleep(PAUSE);
            }
            other => return other.map_err(io::Error::other),
        }
    }
}
/// [`replace`] that reports a file in use at once.
#[cfg(windows)]
pub fn replace_now(source: &Path, target: &Path) -> io::Result<()> {
    move_over(source, target).map_err(io::Error::other)
}
#[cfg(windows)]
fn move_over(source: &Path, target: &Path) -> windows_core::Result<()> {
    use crate::bindings::{MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW};
    use std::os::windows::ffi::OsStrExt;
    use windows_core::PCWSTR;
    let source: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
    let target: Vec<u16> = target.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: owned NUL-terminated buffers live for the synchronous API call.
    // Same directory/volume. MoveFileExW supports both first create and replacement;
    // locked/denied destinations fail without truncating the previous file.
    unsafe {
        MoveFileExW(
            PCWSTR(source.as_ptr()),
            PCWSTR(target.as_ptr()),
            (MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) as u32,
        )
    }
    .ok()
}
#[cfg(not(windows))]
pub fn replace(source: &Path, target: &Path) -> io::Result<()> {
    fs::rename(source, target)
}
#[cfg(not(windows))]
pub use replace as replace_now;

#[cfg(test)]
mod tests {
    use super::*;
    /// What a saved file becomes when written back: its old theme is `taskbar`.
    fn as_written(bytes: &[u8]) -> serde_json::Value {
        let mut value: serde_json::Value = serde_json::from_slice(bytes).unwrap();
        value["theme"] = CLOCK_THEME.into();
        value
    }
    #[test]
    fn log_text_names_the_io_cause_without_a_path() {
        let denied = StoreError::Io(io::Error::from_raw_os_error(5));
        assert!(denied.log_text().starts_with("storage error "));
        assert!(denied.log_text().contains("(os error 5)"));
        let custom = StoreError::Io(io::Error::new(io::ErrorKind::NotFound, r"C:\Users\x\a"));
        assert_eq!(custom.log_text(), "storage error NotFound");
        assert_eq!(
            StoreError::UnsupportedVersion(11).log_text(),
            "saved preferences use unsupported version 11"
        );
    }

    #[test]
    fn the_data_folder_sweep_removes_only_stale_temporaries_and_old_preserved_copies() {
        use std::time::{Duration, SystemTime};
        let dir = tempfile::tempdir().unwrap();
        let now = SystemTime::now();
        let put = |name: &str, age: u64| {
            let file = File::create(dir.path().join(name)).unwrap();
            file.set_modified(now - Duration::from_secs(age)).unwrap();
        };
        put("preferences.dat", 99_999);
        put("preferences.1.0.tmp", 7_200); // stale
        put("preferences.2.1.tmp", 5); // an in-flight save
        put("preferences.x.1.tmp", 7_200); // not our pattern
        put("preferences.1.2.tmp.bak", 7_200);
        for (n, age) in [(1, 400), (2, 300), (3, 200), (4, 100), (5, 50)] {
            put(&format!("preferences.9.{n}.preserved"), age);
        }
        put("notes.9.9.preserved", 9_999);
        assert_eq!(sweep_data_folder(dir.path(), now), 3);
        let mut left: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(
            left,
            [
                "notes.9.9.preserved",
                "preferences.1.2.tmp.bak",
                "preferences.2.1.tmp",
                "preferences.9.3.preserved",
                "preferences.9.4.preserved",
                "preferences.9.5.preserved",
                "preferences.dat",
                "preferences.x.1.tmp",
            ]
        );
    }

    fn temporary() -> (tempfile::TempDir, LocalPreferencesStore) {
        let dir = tempfile::tempdir().unwrap();
        let store =
            LocalPreferencesStore::temporary(dir.path().join("owned").join("preferences.dat"));
        (dir, store)
    }
    fn changed() -> Preferences {
        Preferences {
            monitors: Monitors::All,
            font_size_pt: 24,
            cover_notifications: true,
            ..Preferences::default()
        }
    }
    #[test]
    fn retained_v1_fixtures_decode_and_preserve_the_encoding_contract() {
        for (bytes, expected, completed) in [
            (
                include_bytes!("../tests/fixtures/preferences/v1-defaults.json").as_slice(),
                Preferences::default(),
                false,
            ),
            (
                include_bytes!("../tests/fixtures/preferences/v1-custom.json").as_slice(),
                Preferences {
                    format: "%Y-%m-%d %H:%M:%S".into(),
                    cover_notifications: false,
                    ..changed()
                },
                true,
            ),
        ] {
            let stored = decode(bytes).unwrap();
            assert_eq!(stored.preferences.draft(), expected);
            assert_eq!(stored.first_run_completed, completed);
            let original: serde_json::Value = serde_json::from_slice(bytes).unwrap();
            let encoded: serde_json::Value =
                serde_json::from_slice(&encode(&stored).unwrap()).unwrap();
            let mut expected = original;
            expected["theme"] = CLOCK_THEME.into();
            expected["version"] = 14.into();
            expected["cover_notifications"] = false.into();
            expected["update_check_enabled"] = false.into();
            expected["updates"] = serde_json::json!({"last_update_check":null,"last_notified_version":null,"backoff_until":0});
            expected["bold"] = false.into();
            expected["italic"] = false.into();
            expected["cover_windows_clock"] = false.into();
            assert_eq!(encoded, expected);
        }
    }
    #[test]
    fn migration_preserves_original_reopens_v2_and_matches_retained_target() {
        for (source, target) in [
            (
                include_bytes!("../tests/fixtures/preferences/v1-defaults.json").as_slice(),
                include_bytes!("../tests/fixtures/preferences/v14-defaults.json").as_slice(),
            ),
            (
                include_bytes!("../tests/fixtures/preferences/v1-custom.json").as_slice(),
                include_bytes!("../tests/fixtures/preferences/v14-custom.json").as_slice(),
            ),
            (
                include_bytes!("../tests/fixtures/preferences/v12-defaults.json").as_slice(),
                include_bytes!("../tests/fixtures/preferences/v14-defaults.json").as_slice(),
            ),
            (
                include_bytes!("../tests/fixtures/preferences/v12-custom.json").as_slice(),
                include_bytes!("../tests/fixtures/preferences/v14-custom.json").as_slice(),
            ),
            (
                include_bytes!("../tests/fixtures/preferences/v13-defaults.json").as_slice(),
                include_bytes!("../tests/fixtures/preferences/v14-defaults.json").as_slice(),
            ),
            (
                include_bytes!("../tests/fixtures/preferences/v13-custom.json").as_slice(),
                include_bytes!("../tests/fixtures/preferences/v14-custom.json").as_slice(),
            ),
        ] {
            let (_dir, store) = temporary();
            fs::create_dir_all(store.path.parent().unwrap()).unwrap();
            fs::write(&store.path, source).unwrap();
            let path = store.path.clone();
            let session = PreferenceSession::open(store);
            assert!(session.load_error().is_none());
            assert!(!session.active().update_check_enabled());
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&fs::read(&path).unwrap()).unwrap(),
                as_written(target)
            );
            let backups: Vec<_> = fs::read_dir(path.parent().unwrap())
                .unwrap()
                .flatten()
                .filter(|e| e.path().extension().is_some_and(|s| s == "preserved"))
                .collect();
            assert_eq!(backups.len(), 1);
            assert_eq!(fs::read(backups[0].path()).unwrap(), source);
            let reopened = PreferenceSession::open(LocalPreferencesStore::temporary(path));
            assert_eq!(reopened.active(), session.active());
            assert_eq!(
                reopened.first_run_completed(),
                session.first_run_completed()
            );
        }
    }
    #[test]
    fn background_commits_preserve_settings_and_failed_writes_do_not_publish() {
        let mut session = PreferenceSession::open(MemoryPreferencesStore::default());
        session.apply(changed()).unwrap();
        let history = UpdateHistory {
            last_update_check: Some(123),
            last_notified_version: Some("1.2.3".into()),
            backoff_until: 456,
        };
        session.save_update_history(history.clone()).unwrap();
        session.apply(Preferences::default()).unwrap();
        assert_eq!(session.update_history(), &history);
        let mut failed = PreferenceSession::open(FailingStore(MemoryPreferencesStore::default()));
        assert!(failed.save_update_history(history).is_err());
        assert_eq!(failed.update_history(), &UpdateHistory::default());
    }
    #[test]
    fn update_history_that_decode_rejects_is_never_saved() {
        let mut session = PreferenceSession::open(MemoryPreferencesStore::default());
        for version in ["1.2.3-rc.1", "not a version", &"9".repeat(300)] {
            let history = UpdateHistory {
                last_notified_version: Some(version.into()),
                ..UpdateHistory::default()
            };
            assert!(session.save_update_history(history).is_err());
            assert_eq!(session.update_history(), &UpdateHistory::default());
        }
    }

    #[test]
    fn failed_migration_preservation_or_commit_keeps_input_and_checks_off() {
        struct MigrationFailure {
            store: LocalPreferencesStore,
            preserve_fails: bool,
        }
        impl PreferencesStore for MigrationFailure {
            fn load(&self) -> Result<StoredPreferences, StoreError> {
                self.store.load()
            }
            fn save(&mut self, value: &StoredPreferences) -> Result<(), StoreError> {
                if self.preserve_fails {
                    return Err(io::Error::other("injected preservation failure").into());
                }
                self.store.preserve_for_recovery()?;
                self.store
                    .write(value, || Err(io::Error::other("injected commit failure")))
            }
            fn preserve_for_recovery(&mut self) -> Result<(), StoreError> {
                self.store.preserve_for_recovery()
            }
        }
        for preserve_fails in [true, false] {
            let (_dir, store) = temporary();
            let source = include_bytes!("../tests/fixtures/preferences/v1-custom.json");
            fs::create_dir_all(store.path.parent().unwrap()).unwrap();
            fs::write(&store.path, source).unwrap();
            let path = store.path.clone();
            let mut session = PreferenceSession::open(MigrationFailure {
                store,
                preserve_fails,
            });
            assert!(session.load_error().is_some());
            assert_eq!(session.active().format_source(), "%Y-%m-%d %H:%M:%S");
            assert!(!session.active().update_check_enabled());
            assert!(
                session
                    .save_update_history(UpdateHistory::default())
                    .is_err()
            );
            assert_eq!(fs::read(path).unwrap(), source);
        }
    }

    #[test]
    fn retained_v2_update_state_roundtrips_and_survives_settings_commit() {
        let bytes = include_bytes!("../tests/fixtures/preferences/v2-updates-enabled.json");
        let stored = decode(bytes).unwrap();
        // The released format: its original is kept when this version rewrites it.
        assert!(stored.needs_migration);
        assert!(stored.preferences.update_check_enabled());
        assert_eq!(
            stored.updates.last_notified_version.as_deref(),
            Some("1.2.3")
        );
        // Saving a v2 file upgrades it to the current version.
        let mut expected = as_written(bytes);
        expected["version"] = 14.into();
        expected["cover_notifications"] = false.into();
        expected["bold"] = false.into();
        expected["italic"] = false.into();
        expected["cover_windows_clock"] = false.into();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&encode(&stored).unwrap()).unwrap(),
            expected
        );
        let expected = stored.updates.clone();
        let mut session = PreferenceSession::open(MemoryPreferencesStore {
            value: Some(stored),
        });
        session.apply(changed()).unwrap();
        let reopened = PreferenceSession::open(session.store);
        assert_eq!(reopened.update_history(), &expected);
    }

    #[test]
    fn a_declined_link_offer_is_saved_alone_and_kept_by_later_saves() {
        let bytes =
            include_bytes!("../tests/fixtures/preferences/v14-template-links-declined.json");
        let stored = decode(bytes).unwrap();
        assert!(stored.template_links_declined && !stored.needs_migration);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&encode(&stored).unwrap()).unwrap(),
            as_written(bytes)
        );

        let (_dir, store) = temporary();
        let path = store.path.clone();
        let mut session = PreferenceSession::open(store);
        session.apply(changed()).unwrap();
        let before = written(&path);
        assert_eq!(before.get("template_links_declined"), None);
        session.decline_template_links().unwrap();
        let mut expected = before;
        expected["template_links_declined"] = true.into();
        assert_eq!(written(&path), expected);
        session.apply(Preferences::default()).unwrap();
        let reopened = PreferenceSession::open(LocalPreferencesStore::temporary(path));
        assert!(reopened.template_links_declined());
    }

    #[test]
    fn a_declined_link_offer_is_not_written_while_saving_is_blocked() {
        for source in [&br#"{"version":999}"#[..], b"damaged"] {
            let (_dir, store) = temporary();
            fs::create_dir_all(store.path.parent().unwrap()).unwrap();
            fs::write(&store.path, source).unwrap();
            let path = store.path.clone();
            let mut session = PreferenceSession::open(store);
            assert!(session.decline_template_links().is_err());
            assert!(session.template_links_declined());
            assert_eq!(fs::read(&path).unwrap(), source);
        }
        let mut failed = PreferenceSession::open(FailingStore(MemoryPreferencesStore::default()));
        assert!(failed.decline_template_links().is_err());
        assert!(failed.template_links_declined());
    }

    fn written(path: &Path) -> serde_json::Value {
        serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
    }

    /// A completed first run as 0.5.0 left it: version 10, without a stored version.
    fn updated_from_0_5() -> (tempfile::TempDir, PathBuf) {
        let (dir, store) = temporary();
        let path = store.path.clone();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut document: serde_json::Value = serde_json::from_slice(include_bytes!(
            "../tests/fixtures/preferences/v10-defaults.json"
        ))
        .unwrap();
        document["first_run_completed"] = true.into();
        fs::write(&path, serde_json::to_vec(&document).unwrap()).unwrap();
        (dir, path)
    }

    /// A release with changes in 0.6.0 that are worth a notification.
    fn release(running: &str) -> whats_new::Release<'_> {
        whats_new::Release {
            running,
            notes: "0.6.0",
            highlight: "0.6.0",
        }
    }
    fn open(path: &Path) -> PreferenceSession<LocalPreferencesStore> {
        PreferenceSession::open(LocalPreferencesStore::temporary(path.to_path_buf()))
    }

    #[test]
    fn a_new_installation_stores_its_version_with_the_first_run() {
        let (_dir, store) = temporary();
        let path = store.path.clone();
        let mut session = PreferenceSession::open(store);
        assert!(!session.announces_update(&release("99.0.0")));
        // Applying during the first run is not the end of it.
        session.apply(changed()).unwrap();
        assert_eq!(written(&path).get("last_seen_version"), None);
        assert!(!session.announces_update(&release("99.0.0")));
        session.complete_first_run().unwrap();
        assert_eq!(
            written(&path)["last_seen_version"],
            whats_new::RELEASE.running
        );
    }

    #[test]
    fn quiet_starts_alone_are_enough_to_hear_of_an_update() {
        let (_dir, store) = temporary();
        let path = store.path.clone();
        let mut session = PreferenceSession::open(store);
        session.quiet_start(&release("0.5.0")).unwrap();
        assert_eq!(written(&path)["last_seen_version"], "0.5.0");
        assert!(!session.first_run_completed());
        assert!(!session.announces_update(&release("0.5.0")));
        // Later starts write nothing, also after an update.
        let before = fs::read(&path).unwrap();
        let mut session = open(&path);
        session.quiet_start(&release("0.6.0")).unwrap();
        assert_eq!(fs::read(&path).unwrap(), before);
        assert!(session.announces_update(&release("0.6.0")));
        assert!(session.notifies_update(&release("0.6.0")));
        // The first run comes first and does not end the announcement.
        session.complete_first_run().unwrap();
        assert!(open(&path).announces_update(&release("0.6.0")));
        // Neither a completed first run nor unusable preferences are touched.
        let (_dir, path) = updated_from_0_5();
        let mut session = open(&path);
        session.quiet_start(&release("0.6.0")).unwrap();
        assert_eq!(written(&path).get("last_seen_version"), None);
        fs::write(&path, b"damaged").unwrap();
        open(&path).quiet_start(&release("0.6.0")).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"damaged");
    }

    #[test]
    fn an_update_is_announced_until_the_changes_are_seen() {
        let (_dir, path) = updated_from_0_5();
        let mut session = open(&path);
        // Opening migrated the file; asking writes nothing more.
        let before = fs::read(&path).unwrap();
        let release = release("0.6.0");
        assert!(session.announces_update(&release));
        assert!(session.notifies_update(&release));
        assert_eq!(fs::read(&path).unwrap(), before);
        // Other saves neither end nor store it.
        session.apply(changed()).unwrap();
        session.decline_template_links().unwrap();
        assert_eq!(written(&path).get("last_seen_version"), None);
        assert!(session.announces_update(&release));

        let mut expected = written(&path);
        session.release_notes_seen(&release).unwrap();
        expected["last_seen_version"] = "0.6.0".into();
        assert_eq!(written(&path), expected);
        assert!(!session.announces_update(&release));
        assert!(!session.notifies_update(&release));
        // Reset and later saves keep it.
        session.apply(session.reset_draft()).unwrap();
        session
            .save_update_history(UpdateHistory::default())
            .unwrap();
        assert_eq!(written(&path)["last_seen_version"], "0.6.0");
        assert!(!open(&path).announces_update(&release));
    }

    #[test]
    fn the_notification_is_stored_once_and_leaves_the_menu_item() {
        let (_dir, path) = updated_from_0_5();
        let mut session = open(&path);
        let release = release("0.6.0");
        let mut expected = written(&path);
        session.update_notified(&release).unwrap();
        expected["last_notified_notes_version"] = "0.6.0".into();
        assert_eq!(written(&path), expected);
        assert!(!session.notifies_update(&release));
        assert!(session.announces_update(&release));
        session.apply(changed()).unwrap();
        let mut session = open(&path);
        assert!(!session.notifies_update(&release));
        assert!(session.announces_update(&release));
        // Nothing more to write, and seeing the changes keeps the mark.
        let before = fs::read(&path).unwrap();
        session.update_notified(&release).unwrap();
        assert_eq!(fs::read(&path).unwrap(), before);
        session.release_notes_seen(&release).unwrap();
        assert_eq!(written(&path)["last_notified_notes_version"], "0.6.0");
    }

    #[test]
    fn nothing_new_writes_nothing() {
        let (_dir, path) = updated_from_0_5();
        drop(open(&path));
        let mut document = written(&path);
        document["last_seen_version"] = "0.7.0".into();
        fs::write(&path, serde_json::to_vec(&document).unwrap()).unwrap();
        let before = fs::read(&path).unwrap();
        // A patch update and a downgrade.
        for running in ["0.7.1", "0.6.0"] {
            let mut session = open(&path);
            assert!(!session.announces_update(&release(running)));
            assert!(!session.notifies_update(&release(running)));
            session.release_notes_seen(&release(running)).unwrap();
            session.update_notified(&release(running)).unwrap();
            assert_eq!(fs::read(&path).unwrap(), before);
            session.apply(changed()).unwrap();
            assert_eq!(written(&path)["last_seen_version"], "0.7.0");
            fs::write(&path, &before).unwrap();
        }
    }

    #[test]
    fn a_stored_version_that_is_none_costs_only_itself() {
        for value in [
            serde_json::Value::from("soon"),
            serde_json::Value::from(6),
            serde_json::json!({"major": 1}),
        ] {
            let (_dir, path) = updated_from_0_5();
            drop(open(&path));
            let mut document = written(&path);
            document["last_seen_version"] = value.clone();
            document["last_notified_notes_version"] = value;
            fs::write(&path, serde_json::to_vec(&document).unwrap()).unwrap();
            let mut session = open(&path);
            assert!(session.load_error().is_none());
            assert_eq!(session.active().format_source(), "%H:%M\n%g%V.%u");
            assert!(session.announces_update(&release("0.6.0")));
            assert!(session.notifies_update(&release("0.6.0")));
            session.release_notes_seen(&release("0.6.0")).unwrap();
            assert_eq!(written(&path)["last_seen_version"], "0.6.0");
        }
    }

    #[test]
    fn unusable_preferences_announce_nothing_and_a_failed_save_ends_it() {
        let release = release("0.6.0");
        for source in [&br#"{"version":999}"#[..], b"damaged"] {
            let (_dir, store) = temporary();
            fs::create_dir_all(store.path.parent().unwrap()).unwrap();
            fs::write(&store.path, source).unwrap();
            let path = store.path.clone();
            let mut session = PreferenceSession::open(store);
            assert!(!session.announces_update(&release));
            assert!(!session.notifies_update(&release));
            session.release_notes_seen(&release).unwrap();
            session.update_notified(&release).unwrap();
            assert_eq!(fs::read(&path).unwrap(), source);
        }
        let mut stored = MemoryPreferencesStore::default();
        stored
            .save(&StoredPreferences {
                first_run_completed: true,
                ..Default::default()
            })
            .unwrap();
        let mut failed = PreferenceSession::open(FailingStore(stored));
        assert!(failed.notifies_update(&release));
        assert!(failed.update_notified(&release).is_err());
        assert!(!failed.notifies_update(&release));
        assert!(failed.announces_update(&release));
        assert!(failed.release_notes_seen(&release).is_err());
        assert!(!failed.announces_update(&release));
    }

    #[test]
    fn style_fields_round_trip_and_old_versions_default_them() {
        // v1 files decode with the default style and no custom color.
        let stored = decode(include_bytes!(
            "../tests/fixtures/preferences/v1-defaults.json"
        ))
        .unwrap();
        assert!(!stored.preferences.text_style().bold);
        assert!(!stored.preferences.text_style().italic);
        assert_eq!(stored.preferences.font_color(), None);

        // A version-3 document carrying style survives decode -> encode.
        let doc = serde_json::json!({
            "version": 3,
            "format": "%H:%M\n%g%V.%u",
            "monitors": "primary",
            "font_size_pt": 9,
            "theme": "system",
            "first_run_completed": false,
            "update_check_enabled": false,
            "updates": {"last_update_check": null, "last_notified_version": null, "backoff_until": 0},
            "bold": true,
            "italic": true,
            "font_color": [18, 52, 86],
            "font_family": "Courier New",
        });
        let stored = decode(serde_json::to_vec(&doc).unwrap().as_slice()).unwrap();
        assert!(stored.preferences.text_style().bold);
        assert!(stored.preferences.text_style().italic);
        assert_eq!(
            stored.preferences.font_color(),
            Some(FontColor::new(18, 52, 86))
        );
        assert_eq!(stored.preferences.font_family(), Some("Courier New"));
        let again: serde_json::Value = serde_json::from_slice(&encode(&stored).unwrap()).unwrap();
        assert_eq!(again["bold"], serde_json::json!(true));
        assert_eq!(again["italic"], serde_json::json!(true));
        assert_eq!(again["font_color"], serde_json::json!([18, 52, 86]));
        assert_eq!(again["font_family"], serde_json::json!("Courier New"));

        // A version-3 document missing the style fields is damaged data.
        let mut missing = doc.as_object().unwrap().clone();
        missing.remove("bold");
        assert!(matches!(
            decode(serde_json::to_vec(&missing).unwrap().as_slice()),
            Err(StoreError::DamagedData)
        ));
    }

    #[test]
    fn a_custom_background_is_stored_and_absent_means_off() {
        let bytes = include_bytes!("../tests/fixtures/preferences/v14-background.json");
        let stored = decode(bytes).unwrap();
        assert!(!stored.needs_migration);
        assert_eq!(
            stored.preferences.background_color(),
            Some(FontColor::new(90, 0, 120))
        );
        let again: serde_json::Value = serde_json::from_slice(&encode(&stored).unwrap()).unwrap();
        let expected: serde_json::Value = serde_json::from_slice(bytes).unwrap();
        assert_eq!(again, expected);

        for older in [
            include_bytes!("../tests/fixtures/preferences/v1-custom.json").as_slice(),
            include_bytes!("../tests/fixtures/preferences/v13-custom.json"),
            include_bytes!("../tests/fixtures/preferences/v14-custom.json"),
        ] {
            let stored = decode(older).unwrap();
            assert_eq!(stored.preferences.background_color(), None);
            let written: serde_json::Value =
                serde_json::from_slice(&encode(&stored).unwrap()).unwrap();
            assert!(written.get("background_color").is_none());
        }

        for bad in [
            serde_json::json!([1, 2]),
            serde_json::json!([1, 2, 256]),
            serde_json::json!("#010203"),
        ] {
            let mut doc = expected.clone();
            doc["background_color"] = bad;
            assert!(matches!(
                decode(&serde_json::to_vec(&doc).unwrap()),
                Err(StoreError::DamagedData)
            ));
        }
    }

    #[test]
    fn text_alignment_round_trips_and_centred_is_not_written() {
        let mut doc: serde_json::Value = serde_json::from_slice(include_bytes!(
            "../tests/fixtures/preferences/v7-defaults.json"
        ))
        .unwrap();
        // A version-6 file has no alignment: centred, and due for an upgrade.
        doc["version"] = 6.into();
        let stored = decode(&serde_json::to_vec(&doc).unwrap()).unwrap();
        assert!(stored.needs_migration);
        assert_eq!(
            stored.preferences.text_style().alignment,
            TextAlignment::Center
        );
        let encoded: serde_json::Value = serde_json::from_slice(&encode(&stored).unwrap()).unwrap();
        assert!(encoded.get("text_alignment").is_none());

        doc["version"] = 8.into();
        for (name, alignment) in [
            ("left", TextAlignment::Left),
            ("right", TextAlignment::Right),
        ] {
            doc["text_alignment"] = name.into();
            let stored = decode(&serde_json::to_vec(&doc).unwrap()).unwrap();
            assert_eq!(stored.preferences.text_style().alignment, alignment);
            let encoded: serde_json::Value =
                serde_json::from_slice(&encode(&stored).unwrap()).unwrap();
            assert_eq!(encoded["text_alignment"], serde_json::json!(name));
        }

        doc["text_alignment"] = "justify".into();
        assert!(decode(&serde_json::to_vec(&doc).unwrap()).is_err());
    }

    #[test]
    fn extra_width_and_offset_round_trip_and_v7_files_default_them() {
        let stored = decode(include_bytes!(
            "../tests/fixtures/preferences/v7-defaults.json"
        ))
        .unwrap();
        assert!(stored.needs_migration);
        assert_eq!(stored.preferences.extra_width_dip(), 0);
        assert_eq!(stored.preferences.x_offset_dip(), 0);
        let encoded: serde_json::Value = serde_json::from_slice(&encode(&stored).unwrap()).unwrap();
        assert_eq!(encoded["version"], serde_json::json!(14));
        assert!(encoded.get("extra_width_dip").is_none());
        assert!(encoded.get("x_offset_dip").is_none());

        let custom = decode(include_bytes!(
            "../tests/fixtures/preferences/v8-layout.json"
        ))
        .unwrap();
        assert!(custom.needs_migration);
        assert_eq!(custom.preferences.extra_width_dip(), 24);
        assert_eq!(custom.preferences.x_offset_dip(), -12);
        let encoded: serde_json::Value = serde_json::from_slice(&encode(&custom).unwrap()).unwrap();
        assert_eq!(encoded["extra_width_dip"], serde_json::json!(24));
        assert_eq!(encoded["x_offset_dip"], serde_json::json!(-12));

        let mut doc = encoded;
        doc["extra_width_dip"] = 201.into();
        assert!(matches!(
            decode(&serde_json::to_vec(&doc).unwrap()),
            Err(StoreError::InvalidPreferences(
                PreferencesError::ExtraWidthOutOfRange(201)
            ))
        ));
        doc["extra_width_dip"] = 24.into();
        doc["x_offset_dip"] = 201.into();
        assert!(matches!(
            decode(&serde_json::to_vec(&doc).unwrap()),
            Err(StoreError::InvalidPreferences(
                PreferencesError::OffsetOutOfRange(201)
            ))
        ));
    }

    #[test]
    fn clock_on_left_round_trips_and_v8_files_default_it() {
        let stored = decode(include_bytes!(
            "../tests/fixtures/preferences/v8-defaults.json"
        ))
        .unwrap();
        assert!(stored.needs_migration);
        assert!(!stored.preferences.clock_on_left());
        let encoded: serde_json::Value = serde_json::from_slice(&encode(&stored).unwrap()).unwrap();
        assert_eq!(encoded["version"], serde_json::json!(14));
        assert!(encoded.get("clock_on_left").is_none());

        let custom = decode(include_bytes!(
            "../tests/fixtures/preferences/v12-left-covered.json"
        ))
        .unwrap();
        assert!(custom.needs_migration);
        assert!(custom.preferences.clock_on_left());
        assert!(custom.preferences.cover_windows_clock());
        let encoded: serde_json::Value = serde_json::from_slice(&encode(&custom).unwrap()).unwrap();
        assert_eq!(encoded["clock_on_left"], serde_json::json!(true));
        assert_eq!(encoded["cover_windows_clock"], serde_json::json!(true));
    }

    #[test]
    fn older_files_keep_covering_only_for_a_clock_on_the_left() {
        // Left of the taskbar, saved before covering was stored: stays covered.
        for bytes in [
            include_bytes!("../tests/fixtures/preferences/v9-left.json").as_slice(),
            include_bytes!("../tests/fixtures/preferences/v10-left.json").as_slice(),
        ] {
            let stored = decode(bytes).unwrap();
            assert!(stored.needs_migration);
            assert!(stored.preferences.clock_on_left());
            assert!(stored.preferences.cover_windows_clock());
            let encoded: serde_json::Value =
                serde_json::from_slice(&encode(&stored).unwrap()).unwrap();
            assert_eq!(encoded["version"], serde_json::json!(14));
            assert_eq!(encoded["cover_windows_clock"], serde_json::json!(true));
        }

        // Normal position: the option had no effect, so it takes the new default.
        let stored = decode(include_bytes!(
            "../tests/fixtures/preferences/v10-defaults.json"
        ))
        .unwrap();
        assert!(stored.needs_migration);
        assert!(!stored.preferences.clock_on_left());
        assert!(!stored.preferences.cover_windows_clock());

        // An explicit "off" stays off.
        let stored = decode(include_bytes!(
            "../tests/fixtures/preferences/v10-left-uncovered.json"
        ))
        .unwrap();
        assert!(stored.needs_migration);
        assert!(!stored.preferences.cover_windows_clock());
    }

    #[test]
    fn both_covering_choices_survive_a_restart() {
        for cover in [true, false] {
            for clock_on_left in [true, false] {
                let (_dir, store) = temporary();
                let path = store.path.clone();
                let draft = Preferences {
                    clock_on_left,
                    cover_windows_clock: cover,
                    ..Preferences::default()
                };
                PreferenceSession::open(store).apply(draft.clone()).unwrap();
                let reopened = PreferenceSession::open(LocalPreferencesStore::temporary(path));
                assert_eq!(reopened.active().draft(), draft);
            }
        }
    }

    #[test]
    fn placement_options_round_trip_and_v11_files_default_them() {
        let stored = decode(include_bytes!(
            "../tests/fixtures/preferences/v11-left-covered.json"
        ))
        .unwrap();
        assert!(stored.needs_migration);
        assert!(stored.preferences.cover_windows_clock());
        assert!(!stored.preferences.second_clock());
        assert_eq!(stored.preferences.location(), ClockLocation::Taskbar);
        assert_eq!(stored.preferences.y_offset_dip(), 0);
        assert!(!stored.preferences.pin_to_desktop());

        let bytes = include_bytes!("../tests/fixtures/preferences/v12-placement.json");
        let custom = decode(bytes).unwrap();
        assert!(custom.needs_migration);
        assert!(custom.preferences.second_clock());
        assert_eq!(custom.preferences.location(), ClockLocation::ScreenTop);
        assert_eq!(custom.preferences.y_offset_dip(), -12);
        assert!(custom.preferences.pin_to_desktop());
        let mut expected = as_written(bytes);
        expected["version"] = 14.into();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&encode(&custom).unwrap()).unwrap(),
            expected
        );

        let mut doc: serde_json::Value = serde_json::from_slice(bytes).unwrap();
        doc["location"] = "left".into();
        assert!(matches!(
            decode(&serde_json::to_vec(&doc).unwrap()),
            Err(StoreError::InvalidPreferences(
                PreferencesError::InvalidLocation(_)
            ))
        ));
        doc["location"] = "bottom".into();
        doc["y_offset_dip"] = 201.into();
        assert!(matches!(
            decode(&serde_json::to_vec(&doc).unwrap()),
            Err(StoreError::InvalidPreferences(
                PreferencesError::VerticalOffsetOutOfRange(201)
            ))
        ));
    }

    #[test]
    fn a_current_file_without_the_covering_choice_is_damaged() {
        let mut doc: serde_json::Value = serde_json::from_slice(include_bytes!(
            "../tests/fixtures/preferences/v14-defaults.json"
        ))
        .unwrap();
        doc.as_object_mut().unwrap().remove("cover_windows_clock");
        assert!(matches!(
            decode(&serde_json::to_vec(&doc).unwrap()),
            Err(StoreError::DamagedData)
        ));
    }

    #[test]
    fn click_action_survives_the_round_trip_and_v4_files_stay_readable() {
        // A version-4 document (no click_action field) decodes as the calendar.
        let v4 = serde_json::json!({
            "version": 4,
            "format": "%H:%M\n%g%V.%u",
            "monitors": "primary",
            "font_size_pt": 9,
            "theme": "system",
            "first_run_completed": false,
            "update_check_enabled": false,
            "updates": {"last_update_check": null, "last_notified_version": null, "backoff_until": 0},
            "bold": false,
            "italic": false,
        });
        let stored = decode(serde_json::to_vec(&v4).unwrap().as_slice()).unwrap();
        assert_eq!(*stored.preferences.click_action(), ClickAction::Calendar);

        // A version-5 document carrying the launch path survives decode -> encode.
        let mut v5 = v4.as_object().unwrap().clone();
        v5.insert("version".into(), serde_json::json!(5));
        v5.insert(
            "click_action".into(),
            serde_json::json!("C:\\Tools\\clock.bat"),
        );
        let stored = decode(serde_json::to_vec(&v5).unwrap().as_slice()).unwrap();
        assert_eq!(
            *stored.preferences.click_action(),
            ClickAction::Launch("C:\\Tools\\clock.bat".into())
        );
        let again: serde_json::Value = serde_json::from_slice(&encode(&stored).unwrap()).unwrap();
        assert_eq!(again["version"], serde_json::json!(14));
        assert_eq!(
            again["click_action"],
            serde_json::json!("C:\\Tools\\clock.bat")
        );
    }

    #[test]
    fn the_app_calendar_is_stored_and_never_beside_a_launch_path() {
        let bytes = include_bytes!("../tests/fixtures/preferences/v13-app-calendar.json");
        let stored = decode(bytes).unwrap();
        assert!(stored.needs_migration);
        assert_eq!(*stored.preferences.click_action(), ClickAction::AppCalendar);
        let mut expected = as_written(bytes);
        expected["version"] = 14.into();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&encode(&stored).unwrap()).unwrap(),
            expected
        );

        let mut doc: serde_json::Value = serde_json::from_slice(bytes).unwrap();
        doc["click_action"] = "C:\\Tools\\clock.bat".into();
        assert!(matches!(
            decode(&serde_json::to_vec(&doc).unwrap()),
            Err(StoreError::DamagedData)
        ));
    }

    #[test]
    fn the_calendar_theme_is_stored_and_a_bad_one_costs_only_the_theme() {
        let bytes = include_bytes!("../tests/fixtures/preferences/v14-calendar-theme.json");
        let stored = decode(bytes).unwrap();
        assert!(!stored.needs_migration);
        assert_eq!(
            stored.preferences.calendar_theme().stored().as_deref(),
            Some("file:ocean.json")
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&encode(&stored).unwrap()).unwrap(),
            as_written(bytes)
        );

        let mut doc: serde_json::Value = serde_json::from_slice(bytes).unwrap();
        doc["calendar_theme"] = "harbor".into();
        let built_in = decode(&serde_json::to_vec(&doc).unwrap()).unwrap();
        assert_eq!(
            *built_in.preferences.calendar_theme(),
            CalendarTheme::BuiltIn(clock_core::BuiltInTheme::Harbor)
        );
        // Unknown names, paths and other kinds of value: the theme is dropped and
        // everything else stays.
        for bad in [
            serde_json::json!("nonesuch"),
            serde_json::json!("file:..\\..\\x.json"),
            serde_json::json!(r"file:C:\x.json"),
            serde_json::json!("file:con.json"),
            serde_json::json!(7),
            serde_json::json!({"name": "x"}),
            serde_json::Value::Null,
        ] {
            doc["calendar_theme"] = bad.clone();
            let stored = decode(&serde_json::to_vec(&doc).unwrap()).unwrap();
            assert_eq!(
                *stored.preferences.calendar_theme(),
                CalendarTheme::FollowWindows,
                "{bad}"
            );
            assert_eq!(stored.preferences.font_size_pt(), 24, "{bad}");
            assert_eq!(*stored.preferences.click_action(), ClickAction::AppCalendar);
        }
    }

    #[test]
    fn the_calendar_layout_is_stored_and_absent_means_the_default() {
        let bytes = include_bytes!("../tests/fixtures/preferences/v14-calendar-layout.json");
        let stored = decode(bytes).unwrap();
        assert!(!stored.needs_migration);
        assert_eq!(
            stored.preferences.calendar_options(),
            CalendarOptions {
                spacing: CalendarSpacing::Compact,
                hide_today: true,
                hide_selected_day: true,
                hide_week_numbers: true,
                view: CalendarView::SideBySide,
            }
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&encode(&stored).unwrap()).unwrap(),
            as_written(bytes)
        );

        let plain = include_bytes!("../tests/fixtures/preferences/v14-defaults.json");
        assert_eq!(
            decode(plain).unwrap().preferences.calendar_options(),
            CalendarOptions::default()
        );
        // Each choice is its own, and only a chosen one is written.
        for spacing in CalendarSpacing::ALL {
            let mut doc = as_written(plain);
            if let Some(name) = spacing.stored() {
                doc["calendar_spacing"] = name.into();
            }
            let one = decode(&serde_json::to_vec(&doc).unwrap()).unwrap();
            assert_eq!(one.preferences.calendar_options().spacing, spacing);
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&encode(&one).unwrap()).unwrap(),
                doc,
                "{spacing:?}"
            );
        }
        for view in CalendarView::ALL {
            let mut doc = as_written(plain);
            if let Some(name) = view.stored() {
                doc["calendar_view"] = name.into();
            }
            let one = decode(&serde_json::to_vec(&doc).unwrap()).unwrap();
            assert_eq!(one.preferences.calendar_options().view, view);
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&encode(&one).unwrap()).unwrap(),
                doc,
                "{view:?}"
            );
        }
        // An unknown view is one month, and everything else stays.
        for bad in [
            serde_json::json!("sideways"),
            serde_json::json!("month "),
            serde_json::json!(true),
            serde_json::json!(["stacked"]),
            serde_json::Value::Null,
        ] {
            let mut doc: serde_json::Value = serde_json::from_slice(bytes).unwrap();
            doc["calendar_view"] = bad.clone();
            let options = decode(&serde_json::to_vec(&doc).unwrap())
                .unwrap()
                .preferences
                .calendar_options();
            assert_eq!(options.view, CalendarView::Month, "{bad}");
            assert_eq!(options.spacing, CalendarSpacing::Compact, "{bad}");
            assert!(options.hide_today && options.hide_week_numbers, "{bad}");
        }
        // Unknown names and other kinds of value: the spacing is dropped and
        // everything else stays.
        for bad in [
            serde_json::json!("huge"),
            serde_json::json!("comfortable "),
            serde_json::json!(true),
            serde_json::json!({"name": "large"}),
            serde_json::Value::Null,
        ] {
            let mut doc: serde_json::Value = serde_json::from_slice(bytes).unwrap();
            doc["calendar_spacing"] = bad.clone();
            let stored = decode(&serde_json::to_vec(&doc).unwrap()).unwrap();
            assert_eq!(
                stored.preferences.calendar_options(),
                CalendarOptions {
                    spacing: CalendarSpacing::Comfortable,
                    hide_today: true,
                    hide_selected_day: true,
                    hide_week_numbers: true,
                    view: CalendarView::SideBySide,
                },
                "{bad}"
            );
            assert_eq!(stored.preferences.font_size_pt(), 24, "{bad}");
        }
        for field in [
            "calendar_hide_today",
            "calendar_hide_selected_day",
            "calendar_hide_week_numbers",
        ] {
            let mut doc = as_written(plain);
            doc[field] = true.into();
            let one = decode(&serde_json::to_vec(&doc).unwrap()).unwrap();
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&encode(&one).unwrap()).unwrap(),
                doc,
                "{field}"
            );
            doc[field] = "yes".into();
            assert!(
                matches!(
                    decode(&serde_json::to_vec(&doc).unwrap()),
                    Err(StoreError::DamagedData)
                ),
                "{field}"
            );
        }
    }

    #[test]
    fn unavailable_store_runs_on_defaults_and_fails_every_save_visibly() {
        let mut session = PreferenceSession::open(UnavailableStore);
        assert!(session.load_error().is_none());
        assert_eq!(session.active().font_size_pt(), 9);
        let error = session.apply(changed()).unwrap_err();
        assert!(matches!(error, StoreError::Io(_)));
        assert_eq!(session.active().font_size_pt(), 9);
        assert!(session.recover(changed()).is_err());
    }
    #[test]
    fn first_save_replacement_and_first_run() {
        let (_dir, store) = temporary();
        let path = store.path.clone();
        let mut session = PreferenceSession::open(store);
        assert!(session.load_error().is_none());
        assert!(!path.exists());
        assert!(!session.first_run_completed());
        session.apply(Preferences::default()).unwrap();
        assert_eq!(
            decode(&fs::read(&path).unwrap())
                .unwrap()
                .preferences
                .draft(),
            Preferences::default()
        );
        session.apply(changed()).unwrap();
        session.complete_first_run().unwrap();
        let session = PreferenceSession::open(LocalPreferencesStore::temporary(path));
        assert_eq!(session.active().draft(), changed());
        assert!(session.first_run_completed());
        assert_eq!(session.reset_draft(), Preferences::default());
        assert_eq!(session.active().draft(), changed());
    }
    #[test]
    fn invalid_values_have_specific_errors() {
        let bytes = encode(&StoredPreferences::default()).unwrap();
        let original: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        for (field, value, expected) in [
            (
                "monitors",
                serde_json::json!("other"),
                PreferencesError::InvalidMonitors("other".into()),
            ),
            (
                "theme",
                serde_json::json!("other"),
                PreferencesError::InvalidTheme("other".into()),
            ),
            (
                "font_size_pt",
                serde_json::json!(-1),
                PreferencesError::FontSizeOutOfRange(-1),
            ),
            (
                "font_size_pt",
                serde_json::json!(256),
                PreferencesError::FontSizeOutOfRange(256),
            ),
            (
                "font_size_pt",
                serde_json::json!(5),
                PreferencesError::FontSizeOutOfRange(5),
            ),
            (
                "font_size_pt",
                serde_json::json!(25),
                PreferencesError::FontSizeOutOfRange(25),
            ),
        ] {
            let mut raw = original.clone();
            raw[field] = value;
            assert!(
                matches!(decode(&serde_json::to_vec(&raw).unwrap()), Err(StoreError::InvalidPreferences(e)) if e == expected)
            );
        }
        let mut raw = original;
        raw["format"] = serde_json::json!("%n");
        assert!(matches!(
            decode(&serde_json::to_vec(&raw).unwrap()),
            Err(StoreError::InvalidPreferences(PreferencesError::Format(_)))
        ));
        for version in [0, 15, u64::MAX] {
            assert!(
                matches!(decode(format!("{{\"version\":{version},\"future\":true}}").as_bytes()), Err(StoreError::UnsupportedVersion(v)) if v == version)
            );
        }
    }
    #[test]
    fn damaged_data_is_preserved_and_recovery_is_explicit() {
        let (_dir, store) = temporary();
        fs::create_dir_all(store.path.parent().unwrap()).unwrap();
        fs::write(&store.path, b"broken original").unwrap();
        let path = store.path.clone();
        let mut session = PreferenceSession::open(store);
        assert!(matches!(
            session.load_error(),
            Some(StoreError::DamagedData)
        ));
        assert_eq!(session.active().draft(), Preferences::default());
        assert!(matches!(
            session.apply(changed()),
            Err(StoreError::RecoveryRequired)
        ));
        assert_eq!(fs::read(&path).unwrap(), b"broken original");
        session.recover(changed()).unwrap();
        assert!(session.load_error().is_none());
        let backups: Vec<_> = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|s| s == "preserved"))
            .collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(fs::read(backups[0].path()).unwrap(), b"broken original");
        assert_eq!(session.active().draft(), changed());
    }
    #[test]
    fn unsupported_version_cannot_be_overwritten() {
        let (_dir, mut store) = temporary();
        fs::create_dir_all(store.path.parent().unwrap()).unwrap();
        let bytes = b"{\"version\":15,\"new_shape\":true}";
        fs::write(&store.path, bytes).unwrap();
        assert!(matches!(
            store.save(&StoredPreferences::default()),
            Err(StoreError::UnsupportedVersion(15))
        ));
        assert!(matches!(
            store.preserve_for_recovery(),
            Err(StoreError::UnsupportedVersion(15))
        ));
        let path = store.path.clone();
        let mut session = PreferenceSession::open(store);
        assert!(matches!(
            session.apply(changed()),
            Err(StoreError::UnsupportedVersion(15))
        ));
        assert!(matches!(
            session.recover(changed()),
            Err(StoreError::UnsupportedVersion(15))
        ));
        assert!(matches!(
            session.complete_first_run(),
            Err(StoreError::UnsupportedVersion(15))
        ));
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
    #[test]
    fn injected_failure_before_replace_preserves_disk_and_cleans_temp() {
        let (_dir, mut store) = temporary();
        store.save(&StoredPreferences::default()).unwrap();
        let before = fs::read(&store.path).unwrap();
        let next = StoredPreferences {
            preferences: changed().validate().unwrap(),
            first_run_completed: true,
            updates: UpdateHistory::default(),
            template_links_declined: false,
            last_seen_version: None,
            last_notified_notes_version: None,
            needs_migration: false,
        };
        assert!(
            store
                .write(&next, || Err(io::Error::other("injected")))
                .is_err()
        );
        assert_eq!(fs::read(&store.path).unwrap(), before);
        assert_eq!(
            fs::read_dir(store.path.parent().unwrap()).unwrap().count(),
            1
        );
    }
    #[cfg(windows)]
    #[test]
    fn a_file_held_open_only_briefly_is_still_replaced() {
        use std::{
            os::windows::fs::OpenOptionsExt,
            time::{Duration, Instant},
        };
        const FILE_SHARE_READ: u32 = 1;
        let hold = |path: &Path| {
            // Readers may join, but nobody may replace the file.
            File::options()
                .read(true)
                .share_mode(FILE_SHARE_READ)
                .open(path)
                .unwrap()
        };
        let (_dir, mut store) = temporary();
        store.save(&StoredPreferences::default()).unwrap();
        let next = StoredPreferences {
            preferences: changed().validate().unwrap(),
            ..StoredPreferences::default()
        };

        let held = hold(&store.path);
        let reader = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            drop(held);
        });
        store.save(&next).unwrap();
        reader.join().unwrap();
        assert_eq!(store.load().unwrap().preferences.draft(), changed());

        // Held for good: it gives up soon and keeps the old file.
        let held = hold(&store.path);
        let started = Instant::now();
        assert!(store.save(&StoredPreferences::default()).is_err());
        assert!(started.elapsed() < Duration::from_secs(5));
        drop(held);
        assert_eq!(store.load().unwrap().preferences.draft(), changed());
    }
    struct FailingStore(MemoryPreferencesStore);
    impl PreferencesStore for FailingStore {
        fn load(&self) -> Result<StoredPreferences, StoreError> {
            self.0.load()
        }
        fn save(&mut self, _: &StoredPreferences) -> Result<(), StoreError> {
            Err(io::Error::other("injected").into())
        }
        fn preserve_for_recovery(&mut self) -> Result<(), StoreError> {
            Ok(())
        }
    }
    #[test]
    fn failed_save_keeps_active_and_first_run() {
        let mut session = PreferenceSession::open(FailingStore(MemoryPreferencesStore::default()));
        assert!(session.apply(changed()).is_err());
        assert!(session.complete_first_run().is_err());
        assert_eq!(session.active().draft(), Preferences::default());
        assert!(!session.first_run_completed());
    }
    #[test]
    fn memory_store_and_reset_draft() {
        let mut session = PreferenceSession::open(MemoryPreferencesStore::default());
        session.apply(changed()).unwrap();
        session.complete_first_run().unwrap();
        let draft = session.reset_draft();
        assert_eq!(session.active().draft(), changed());
        session.apply(draft).unwrap();
        assert!(session.first_run_completed());
        let reopened = PreferenceSession::open(session.store);
        assert_eq!(reopened.active().draft(), Preferences::default());
        assert!(reopened.first_run_completed());
    }
    #[test]
    fn oversized_and_missing_fields_are_damaged() {
        assert!(matches!(decode(b"{}"), Err(StoreError::DamagedData)));
        let (_dir, store) = temporary();
        fs::create_dir_all(store.path.parent().unwrap()).unwrap();
        fs::write(&store.path, vec![b' '; MAX_BYTES as usize + 1]).unwrap();
        assert!(matches!(store.load(), Err(StoreError::DamagedData)));
    }
    #[test]
    fn failed_first_create_and_legacy_files_remain_untouched() {
        let (dir, store) = temporary();
        let legacy = dir.path().join(".elevenclock");
        fs::create_dir(&legacy).unwrap();
        fs::write(legacy.join("legacy-setting"), b"keep").unwrap();
        assert!(
            store
                .write(&StoredPreferences::default(), || Err(io::Error::other(
                    "injected"
                )))
                .is_err()
        );
        assert!(!store.path.exists());
        assert_eq!(
            fs::read_dir(store.path.parent().unwrap()).unwrap().count(),
            0
        );
        let mut session = PreferenceSession::open(store);
        session.apply(changed()).unwrap();
        session.complete_first_run().unwrap();
        session.apply(session.reset_draft()).unwrap();
        assert_eq!(fs::read(legacy.join("legacy-setting")).unwrap(), b"keep");
        assert_eq!(fs::read_dir(legacy).unwrap().count(), 1);
    }
    #[cfg(windows)]
    #[test]
    fn known_folder_constructor_is_app_owned() {
        let store = LocalPreferencesStore::new().unwrap();
        assert!(store.path.is_absolute());
        assert!(
            store
                .path
                .ends_with(Path::new("ElevenClock-rs").join("preferences.dat"))
        );
    }
    #[cfg(windows)]
    #[test]
    fn locked_target_preserves_disk_and_active() {
        use std::os::windows::fs::OpenOptionsExt;
        let (_dir, store) = temporary();
        let path = store.path.clone();
        let mut session = PreferenceSession::open(store);
        session.apply(Preferences::default()).unwrap();
        let before = fs::read(&path).unwrap();
        // Allow reads/writes, deny delete sharing required by MoveFileExW.
        let lock = OpenOptions::new()
            .read(true)
            .share_mode(3)
            .open(&path)
            .unwrap();
        assert!(session.apply(changed()).is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
        assert_eq!(session.active().draft(), Preferences::default());
        drop(lock);
        session.apply(changed()).unwrap();
    }
    #[cfg(windows)]
    #[test]
    fn read_only_target_preserves_disk_and_active() {
        let (_dir, store) = temporary();
        let path = store.path.clone();
        let mut session = PreferenceSession::open(store);
        session.apply(Preferences::default()).unwrap();
        let before = fs::read(&path).unwrap();
        let original_permissions = fs::metadata(&path).unwrap().permissions();
        let mut permissions = original_permissions.clone();
        permissions.set_readonly(true);
        fs::set_permissions(&path, permissions.clone()).unwrap();
        let result = session.apply(changed());
        fs::set_permissions(&path, original_permissions).unwrap();
        assert!(result.is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
        assert_eq!(session.active().draft(), Preferences::default());
    }

    #[test]
    fn the_names_switch_round_trips_and_a_file_without_it_has_it_off() {
        let plain = include_bytes!("../tests/fixtures/preferences/v14-defaults.json");
        assert!(!decode(plain).unwrap().preferences.windows_date_names());
        let bytes = include_bytes!("../tests/fixtures/preferences/v14-windows-names.json");
        let stored = decode(bytes).unwrap();
        assert_eq!(
            stored.preferences.draft(),
            Preferences {
                windows_date_names: true,
                cover_windows_clock: false,
                cover_notifications: false,
                ..Preferences::default()
            }
        );
        // The names themselves are never written, only the choice.
        let named = StoredPreferences {
            preferences: stored
                .preferences
                .clone()
                .with_names(crate::test_names::dutch()),
            ..stored
        };
        let encoded = encode(&named).unwrap();
        assert!(
            !String::from_utf8(encoded.clone())
                .unwrap()
                .contains("maandag")
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&encoded).unwrap(),
            as_written(bytes)
        );
    }

    #[test]
    fn the_second_zone_is_stored_by_key_name_only_when_chosen() {
        let plain = include_bytes!("../tests/fixtures/preferences/v14-defaults.json");
        let defaults = decode(plain).unwrap();
        assert_eq!(defaults.preferences.second_zone(), None);
        let written = String::from_utf8(encode(&defaults).unwrap()).unwrap();
        assert!(!written.contains("second_time_zone"), "{written}");

        let bytes = include_bytes!("../tests/fixtures/preferences/v14-second-zone.json");
        let stored = decode(bytes).unwrap();
        assert_eq!(
            stored.preferences.draft(),
            Preferences {
                format: "%H:%M / NYC %{%H:%M%}".into(),
                // A zone this PC does not have loads and is written back as it is.
                second_zone: Some("No Such Standard Time".into()),
                cover_windows_clock: false,
                cover_notifications: false,
                ..Preferences::default()
            }
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&encode(&stored).unwrap()).unwrap(),
            as_written(bytes)
        );
    }

    #[test]
    fn the_tooltip_is_on_with_the_full_date_and_stored_only_when_it_is_not() {
        let plain = include_bytes!("../tests/fixtures/preferences/v14-defaults.json");
        let defaults = decode(plain).unwrap();
        assert!(defaults.preferences.tooltip().is_some());
        assert_eq!(defaults.preferences.tooltip_format_source(), TOOLTIP_FORMAT);
        let written = String::from_utf8(encode(&defaults).unwrap()).unwrap();
        assert!(!written.contains("tooltip"), "{written}");

        let bytes = include_bytes!("../tests/fixtures/preferences/v14-tooltip.json");
        let stored = decode(bytes).unwrap();
        assert_eq!(
            stored.preferences.draft(),
            Preferences {
                tooltip: false,
                tooltip_format: "%A %-d %B\nweek %V".into(),
                cover_windows_clock: false,
                cover_notifications: false,
                ..Preferences::default()
            }
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&encode(&stored).unwrap()).unwrap(),
            as_written(bytes)
        );
    }
}

#[cfg(test)]
mod inventory_tests {
    use super::*;
    #[test]
    fn inventory_format_reads_committed_data_without_writes_or_error_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.dat");
        let mut store = LocalPreferencesStore {
            path: path.clone(),
            recovery_save_allowed: false,
        };
        assert_eq!(
            store.saved_clock_format().unwrap(),
            Preferences::default().format
        );
        assert!(!path.exists());
        let stored = StoredPreferences {
            preferences: Preferences {
                format: "Work %H:%M\n%Y-%m-%d".into(),
                ..Preferences::default()
            }
            .validate()
            .unwrap(),
            ..StoredPreferences::default()
        };
        store.save(&stored).unwrap();
        let before = fs::read(&path).unwrap();
        assert_eq!(store.saved_clock_format().unwrap(), "Work %H:%M\n%Y-%m-%d");
        assert_eq!(fs::read(&path).unwrap(), before);
        fs::write(&path, b"damaged").unwrap();
        assert!(store.saved_clock_format().is_err());
        assert_eq!(fs::read(&path).unwrap(), b"damaged");
        fs::write(&path, br#"{"version":999}"#).unwrap();
        assert!(matches!(
            store.saved_clock_format(),
            Err(StoreError::UnsupportedVersion(999))
        ));
    }
}
