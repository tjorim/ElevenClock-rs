# Changelog

Highlights from [SlickClock releases](https://github.com/tjorim/slickclock/releases) and the shared
Blurt command bar. See [the roadmap](PLAN.md) for upcoming work.

## Unreleased

- Restored [standalone Blurt](https://github.com/tjorim/slickclock/pull/90) with its own settings,
  word editor, help and calendar. It shares words, history, Notes and bar settings with SlickClock.
- Added [Windows builds and smoke tests](https://github.com/tjorim/slickclock/actions/runs/52838101525)
  for both executables, with separate downloads. Added Clippy to CI.
- Reduced idle redraws, CPU sampling and Notes file checks. Fixed stale IP addresses when offline
  and stopped recursive multi-word commands at the first loop.
- Verified the eight original Blurt main-branch file trees, authors and timestamps against the
  imported history. The import changed commit IDs and did not retain signatures.
- Made SlickClock public and backed up the original Blurt repository before retiring it.
- Adopted Apache-2.0 for SlickClock and Blurt, matching ElevenClock-rs.

## 0.7.0

- Added an hourly chime, Windows sound events, visual feedback, ghost mode, optional Alt-Tab
  visibility and idle fields for the local IP address and free disk space.
- Improved completion, editing shortcuts, macros and the bar menu. Added position locking and
  copying individual words as word-pack text.
- Reduced startup delays, memory use and idle work. Moved slow file, history and Notes operations
  off the command bar thread.

## 0.6.0

- Added extra time zones and a text-only idle bar. Improved sizing across displays.
- Highlighted shared word names and let people choose their Notes file and change text case.

## 0.5.0

- Added a five-step welcome guide with clock format and calendar previews, SlickRun import,
  optional Notes, sign-in settings and shortcuts to Settings. It respects existing choices,
  skips disabled features and can be reopened or postponed.
- Renamed the notes window to Notes and restored its previous position. The `jot` command still works.

## 0.4.0

- Moved input prompts into the command bar and Help into Settings. Added clock help and matched
  Notes to the light and dark appearance of Settings.

## 0.3.0

- Imported Blurt into `crates/blurt` and added a side-by-side word list and editor.
- Moved bar settings and words to JSON and kept Notes and history as plain text in the SlickClock
  folder. Clock settings remain shared with ElevenClock-rs.

## 0.2.0

- Applied SlickClock branding to Settings, the executable icon and the Support page.
- Opened word editing and the calendar inside SlickClock. The `cal` command opens the calendar
  even with the taskbar clock off.

## 0.1.0

- Combined the clock and bar under one tray icon with independent switches, one sign-in setting
  and shared Settings pages for the clock, bar, words and Notes.
- Kept the clock's click actions and disabled its standalone update check in SlickClock.
