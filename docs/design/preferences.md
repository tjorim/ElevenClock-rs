# Saved preferences

`clock-core::Preferences` is the editable Settings draft; only `validate` makes the
`ValidatedPreferences` that the clock runs on. `preferences_store` loads safe defaults on
missing or unusable data, and saves before it publishes a new value. Login startup is not a
preference: Windows owns it ([startup](startup.md)).

## Storage

The file is `preferences.dat` in `%LOCALAPPDATA%\ElevenClock-rs`, beside the logs, found
with `SHGetKnownFolderPath`. Legacy `.elevenclock` preferences, `HOME`, command arguments
and environment variables are never consulted. It is private to the app, not a supported
interface for manual edits, and no security boundary against other processes of the same
user.

Of the [day and month names](settings.md#day-and-month-names) only the choice is saved, so
a changed regional format needs no new file.

The encoding is versioned JSON. Reading rejects unknown and missing fields, so a new field
changes what older builds accept. No legacy import is supported.

A damaged file stays untouched on load and on an ordinary Apply; only an explicit recovery
in Settings replaces it, after copying the original to `preferences.<pid>.<n>.preserved` in
the same folder. An upgrade from an older version keeps such a copy too.

A save writes a new temporary file in the same folder, syncs and closes it, then calls
`MoveFileExW(REPLACE_EXISTING | WRITE_THROUGH)`: there is never a truncated file in place.
The single-instance rule serializes access; the store has no multi-writer transactions and
no file watcher.

The managed launcher can [read the saved format](../inventory.md#optional-clock-format-popularity-reporting)
without writing, migrating or recovering anything. The update history in the same file
follows [update checks](update-check.md#scheduling-and-saved-state).

## Compatibility and retained fixtures

- Retained synthetic files in `crates/clock-windows/tests/fixtures/preferences/` are the
  compatibility inputs. Keep old ones unchanged when changing the writer, and never
  regenerate them from the encoder under test. They hold no real user data.
- Extend the persisted format: add a fixture, also for new enum and optional-field cases.
- A migration keeps the original before committing, publishes values only after a
  successful save, and is tested for upgrade, failed commit, reopening and rollback.
- A file from a newer version is never written, stripped or converted: the older app runs
  on safe defaults and refuses every save, so returning to the newer build finds the file
  intact.
- If older files become unsupported, document that; do not treat them as damaged or
  silently reset them.
