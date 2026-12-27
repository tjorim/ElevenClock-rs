# Saved preferences

## Contracts and encoding

`clock-core::Preferences` is an editable Settings draft. `validate` checks 6–24
integer pt, extra width 0–200, horizontal and vertical offsets −200–200, the clock
location, the left-of-taskbar, second-clock, desktop-pin and Windows-clock cover
flags, and the format string, normalizing CRLF. `ValidatedPreferences` has
private fields and carries the compiled format. Runtime consumers borrow it;
`draft()` returns a separate editable copy. Initial preferences are primary,
9 pt, automatic update checks off and `%H:%M\n%g%V.%u`.

`clock-windows::preferences_store::PreferenceSession` loads safe defaults on
missing data or an error. `load_error()` is the recoverable Settings status.
`apply()` validates and saves before publishing the new active value. A failed
save leaves active preferences and first-run completion unchanged. The caller
retains its editable draft. `reset_draft()` only stages defaults, and does not
reset first-run state. `complete_first_run()` persists internal onboarding state;
login startup is deliberately absent and remains owned by Windows ([startup](startup.md)).

The production store resolves `FOLDERID_LocalAppData` with
`SHGetKnownFolderPath`, then uses a dedicated `ElevenClock-rs` directory, which holds `preferences.dat` and
the bounded logs. It
never consults legacy `.elevenclock` preferences, HOME, command arguments or an
environment override. The directory inherits the current user's LocalAppData
ACLs; the app is standard-user and makes no cross-user store. This is private
application storage, not a security boundary against other processes of the same
user. The filename and encoding are implementation details, not a supported
manual-edit interface.

Maintained Serde + serde_json provide a compact internal UTF-8 encoding with a
version envelope. Reads are capped at 64 KiB; typed payload validation rejects
unknown fields, missing fields, invalid enums, bounds and formats. Version 14
is the current writer; versions 1 through 13 remain readable. Version 3 added
`bold`, `italic` and `font_color`, version 4 the optional `font_family` override,
version 5 the optional left-click `click_action` launch path, version 6 the optional
`cover_notifications` opt-in, version 7
the optional `text_alignment` (`left` or `right`; absent means centred), version 8
the optional `extra_width_dip` (0–200) and `x_offset_dip` (−200–200); absent means 0,
version 9 the optional `clock_on_left` flag; absent means the overlay stays over
the Windows clock, and version 10 the `cover_windows_clock` flag, stored only when
off. Version 11 always stores it and defaults it to off. Version 12 added the
optional `second_clock` and `pin_to_desktop` flags, `location` (`top` or `bottom`;
absent means on the taskbar) and `y_offset_dip` (−200–200); absent means off or 0.
Version 13 added the optional `app_calendar` flag: a left click opens the ElevenClock
calendar. With neither it nor `click_action`, a click opens the Windows calendar, so
upgrades keep that; a file with both is damaged.
Version 14 added the optional `calendar_theme`: a built-in theme's identifier or
`file:` and the file name of a [theme](../calendar-themes.md); absent means *Follow
Windows*. A value that is unknown or not an allowed file name is read as *Follow the
clock*, and the rest of the preferences is kept. Version 14 also added the optional
`background_color`, the clock's custom background as red, green and blue (absent means
off), and for the calendar's [layout](interaction.md#layout) `calendar_spacing` (`compact`
or `large`; absent means comfortable), `calendar_view` (`continuous`, `stacked` or
`side_by_side`; absent means one month) and the `calendar_hide_today`,
`calendar_hide_selected_day` and `calendar_hide_week_numbers` flags; they are stored only
when chosen. A spacing or view that is unknown is read as the default, and the rest of the
preferences is kept.
Version 14 also added `template_links_declined`, stored only after the user answers **No**
to [turning template links on](templates.md#windows-link-registration). It is not part of
the Settings draft: it is saved at once with the committed preferences, later saves keep
it, and nothing is written while saving is blocked.
Version 14 also added `last_seen_version` and `last_notified_notes_version` for
[what's new](settings.md#whats-new-after-an-update): the version whose changes the user has
seen, written when the first run completes, at the first start without a window before
that, and when the changes are opened or dismissed,
and the version the user was notified about, written once when the notification is shown.
Neither is part of the Settings draft: Cancel and Reset to defaults leave them, other saves
keep them, and any later start writes nothing for them. A value that is not text or not a
version counts as absent and costs nothing else; the next write replaces it.
In a file older than version 11 without `cover_windows_clock`, a clock on the left keeps covering on, so it looks as before; otherwise the
default applies. Replacement placement always covers that slot.
The `theme` value is always written as `taskbar`, as the clock matches its taskbar.
`system`, `light` and `dark` from older files load and mean the same. No legacy import is
supported.

Opening an older file copies and flushes the original before atomically committing
version 14. A version 1 file retains format, monitors, font and onboarding;
`update_check_enabled` is false and the update history starts empty. A version 2
file also retains its update consent and history. A failed preservation or commit
leaves the original intact, keeps its values in use and blocks background writes
until recovery in Settings.
Unsupported versions (including newer versions) are detected before decoding
version-specific fields, preserved and blocked from all save/recovery actions.

Damaged/invalid data stays untouched on load and ordinary Apply. Settings must
present an explicit recovery action calling `recover(draft)`: it validates the
draft, copies and flushes the original into a uniquely named preservation file,
then saves. The copies are named `preferences.<pid>.<n>.preserved` and stay in the data
folder (`%LOCALAPPDATA%\ElevenClock-rs`, beside `preferences.dat`); a version upgrade
makes one too. At start the primary instance keeps the newest three and removes older
ones, matching the exact name pattern only. If preservation or save fails,
the old disk data and active value remain. Recovery state clears only after
success. `StoreError` distinguishes I/O, damaged data, invalid preference fields,
unsupported version and required recovery. Its Display messages omit paths.

Saves use create-new same-directory temporary files (`preferences.<pid>.<n>.tmp`; one
left by a killed process is removed at the next start once it is an hour old), write_all, sync_all and
close before `MoveFileExW(REPLACE_EXISTING | WRITE_THROUGH)`. This documented
Windows operation handles first creation and existing-target replacement on the
same volume without a truncate-in-place window. Failures remove the temporary
file best-effort. A process kill may leave an ignored temporary file; it cannot
be mistaken for committed preferences. There is no watcher, reload operation or
per-monitor override. Presentation-only sharing and the separate named-preset library
are described in [templates](templates.md); they do not export this internal preference file.
The runtime's single-instance coordinator
serializes app access; this store does not claim multi-writer transactions.

The public safe storage trait supports in-memory tests; filesystem path injection
is private to unit tests.

## Tests

The Windows job in `rust-ci.yml` runs the real persistence tests, including first create/replacement,
locked-target (delete sharing denied), read-only denied-target and injected
pre-replacement failure. These tests need no interactive desktop. Portable tests cover defaults, invalid stored
values, unsupported versions, corrupt/oversized data, preservation/recovery,
active rollback, reset draft and first-run persistence.

## Compatibility and retained fixtures

Retained synthetic files live in `crates/clock-windows/tests/fixtures/preferences/`.
`v1-defaults.json` records initial onboarding and defaults; `v1-custom.json` records
non-default values and completed onboarding. Portable store tests decode them and
compare encoded values with their retained JSON structure, independently of field
order and whitespace. Keep old fixtures unchanged when changing the writer: do not
regenerate compatibility inputs from the encoder under test. Fixtures contain no
real user data. Add a fixture when extending the persisted contract, including
relevant enum/optional-field cases; ordinary same-format UI changes need none.

Version 2 adds the editable `update_check_enabled` flag and private update history:
`last_update_check` (UTC epoch seconds or none), `last_notified_version` (or none),
and `backoff_until` (UTC epoch seconds). The `v14-defaults.json` and `v14-custom.json`
fixtures record the expected migrated values, and `v14-calendar-theme.json`,
`v14-calendar-layout.json`, `v14-background.json` and `v14-template-links-declined.json`
the version 14 choices. `v13-defaults.json`, `v13-custom.json` and `v13-app-calendar.json` remain as
version 13 inputs. `v12-defaults.json`, `v12-custom.json`, `v12-left-covered.json` (a stored
covering choice) and `v12-placement.json` (the placement fields) remain as version 12
inputs;
`v11-defaults.json`, `v11-custom.json` and `v11-left-covered.json` remain as version 11
inputs, `v8-defaults.json`, `v8-custom.json` and `v8-layout.json` remain as
version 8 inputs, `v9-defaults.json`, `v9-custom.json` and `v9-left.json` as version 9
inputs, and `v10-defaults.json`, `v10-custom.json`, `v10-left.json` and
`v10-left-uncovered.json` as version 10 inputs. `v2-updates-enabled.json` records
opt-in with nonempty attempt, notification and backoff state. The UI thread serializes background
history commits and Settings Apply through the same session, preserving unsaved
drafts and the latest committed opt-in. Attempt time is saved before dispatch;
notification version is saved before the tray call. Failed saves prevent those
actions. A future attempt time defers checks after clock rollback. Managed mode
and the [machine policy](../adr/0003-update-checks.md#machine-policy) ignore the flag and
keep it intact, including when other Settings are applied.

An older executable treats version 14 as unsupported and cannot save it;
returning to this executable retains the version 14 data. A migration must preserve
its original input before committing and publish active values only after a successful save. Retain
fixtures for every supported source version and expected target, with tests for
upgrade, interrupted/failed commit, reopening and rollback expectations. If older
files become unsupported, document that explicitly rather than treating them as
corrupt or silently resetting them.

Downgrade safety today means an older app uses safe defaults and refuses to write
an unsupported version, including Apply, recovery and onboarding completion. It
must not strip unfamiliar fields or convert the file to its own schema. A user can
return to the compatible executable with the original bytes intact. Existing
`unsupported_version_cannot_be_overwritten` tests cover the store/session boundary;
`damaged_data_is_preserved_and_recovery_is_explicit` covers malformed originals and
byte-for-byte preservation. Keep these protections when adding migrations, without
replicating them in a separate framework.

## Optional managed inventory format read

The managed launcher's administrator-controlled `include_clock_format` setting can
include only the committed format source in inventory. `saved_clock_format` reads
through the existing bounded decoder without writing/migrating/recovering any file.
A missing file means the built-in default; read/validation/version failures remain
unavailable instead of being reported as a user-selected default. Unsaved drafts,
rendered date/time text and other preference fields are not exported. Collection
runs only in the opted-in managed helper, not in the app or Settings callbacks; see
[managed inventory](../managed-deployment.md#optional-clock-format-popularity-reporting).
