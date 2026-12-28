# Decisions

For developers. Choices that were weighed against real alternatives: what was decided, why,
and what was rejected. How the result works is described in the
[design pages](developers.md#design), which change with the code. An entry changes only
when its decision does.

## Finding the taskbar clock

**Decided.** The app draws over a clock only when [discovery](design/discovery.md) has
proven where exactly it is, from properties that do not depend on the language. In every
other case the Windows clock is left alone. All blocking shell and UI Automation work runs
in a short-lived helper process: the app's own executable, started with a private marker.

**Why.** A taskbar rectangle or an accessibility button alone is no proof of a clock-only
target: its bounds can also hold the notification or Show Desktop button. A blocked UI
Automation provider cannot be cancelled, and nothing shows that `CoCancelCall` or dropping
interfaces ends it in bounded time. Terminating a process does. The app's own executable
is already there, is the exact same build and carries the per-monitor-v2 manifest, without
which rectangles are wrong. A marker on the command line is visible in the process list,
and unrelated child processes cannot inherit it by accident.

**Rejected.**

- Guessed fixed slots and localized labels: wrong on other layouts and languages.
- Injection into Explorer.
- Sending UI Automation interfaces across threads.
- Abandoning a blocked thread and starting another: blocked threads pile up.
- Treating a timeout as COM cancellation: the call is still running.
- A second helper executable: one more file to build, ship and keep in step.
- A mode flag in the environment instead of the marker.

## Update checks

**Decided.** The app can ask GitHub Releases whether a newer version exists: on **Check
now**, and daily only after an explicit opt-in. It never downloads or installs. Managed
copies never check, and a machine policy turns the checks off. One executable serves all
packages. [Privacy](privacy.md) says what is sent; [update checks](design/update-check.md)
has the rules.

**Why.** People who installed the app themselves cannot otherwise tell that a release
exists. The clock stays usable offline and without an account. WinHTTP and a small version
parser meet this narrow need without adding to what is shipped. The request connects
directly, so it never sends traffic or credentials to a proxy that the user did not choose
for this app. The organization deploys a managed copy's versions, so it must not offer a
second source of updates.

**Rejected.**

- Silent checks at startup, checks that are on by default, or a first-run question: the
  user has to ask for network traffic.
- Following the system proxy (`WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY`, with authentication
  still off): the request could then send traffic to a proxy that nobody chose for the app.
- A separate build for managed copies: one executable is simpler, and tests show that the
  network is out of reach in managed mode.
- An HTTP or version crate, or an async runtime.
- Downloading or installing updates.

## Managed deployment through a launcher

**Decided.** For central deployment, a small launcher in the managed ZIP copies the app
from one source to a fixed folder of the user, starts it and exits
([design](design/managed-launcher.md), [guide](managed-deployment.md)). The copy follows
the central version at launch and sign-in only, and a running app is never replaced or
restarted.

**Why.** Run from a share, the app starts slower, is gone when the share is out of reach
(off the network or VPN), is hard to replace while users run it, falls under other Windows
trust rules and has no stable path for sign-in. The discovery helper restarts the app's
own file, so that file has to be local.

**Rejected.**

- Running the app from the share.
- A silent per-user installer in a script, or a separate managed installer: installer
  prompts, a check that blocks while the app runs, execution policy, and two installers
  sharing one AppId.
- A PowerShell launcher: execution policy, a console window flash, and it cannot be
  tested in CI.
- The app itself as launcher: it would run from the share again.
- A Run value that administrators register for the launcher: startup would be in two
  places.
- A separate managed build without update code.
- Restarting a running app when a new version appears: it interrupts users.
- An administrator's file with source and destination: the source is where the launcher
  runs from, and the destination is fixed. The only file is the opt-in for
  [inventory](inventory.md).
- A folder of its own with "managed" in the name: the installer and the launcher share one
  folder and refuse each other instead.

**Converting a managed copy** (`/REPLACEOTHER`). Rejected: writing the uninstall entry
before the files, because an interrupted setup would leave a managed copy whose launcher
refuses to run; and running `--uninstall` first, because it removes the startup choice and
the app before the new files are there.

**Template links** are the one thing the launcher turns on by itself, once, because users
did not find the step that the website's button needs. Rejected: registering at every
start, which would undo the user's *off*; a value in the app's preferences, which the
launcher does not write; and taking over a registration whose program is gone, which stays
the user's own action in Settings.

## Date and time values

**Decided.** A moment is a `time::OffsetDateTime`, with default features off. The
[format language](../crates/clock-core/FORMAT.md) does not use a library formatter: the
project renders each token itself.

**Why.** The library used before is unmaintained and has no patched release
([RUSTSEC-2026-0543](https://rustsec.org/advisories/RUSTSEC-2026-0543)). The clock needs
one value, an instant seen at a UTC offset. `time` has it: a `Copy` type whose equality and
order compare the instant, which the reducer relies on. Because the project owns the text,
a change of library cannot change what users see without failing the format tests.

**Rejected.**

- `jiff`: maintained, but its value with an offset holds a time zone and is not `Copy`. The
  project would have to carry zone rules that the clock does not have, or write its own
  type of timestamp and offset. The few more small crates of `time` cost less.
- Calendar arithmetic of our own: ISO weeks, leap years and offsets to maintain without a
  reason to own them.

## Drawing without a UI library

**Decided.** The clock, the [calendar pop-up](design/interaction.md#elevenclock-calendar)
and the [Settings window](design/settings.md) are drawn with our own Win32, DirectWrite and
Direct2D code: no UI library, performance first. The calendar and Settings have their own
UI Automation code. Settings keeps standard Windows edit controls for text, runs in the
clock's process and follows the colors of Windows, without a theme setting.

**Why.** The same calendar and the same Settings page were built three ways and run on
Windows in CI. Our own code was much the smallest and the fastest to appear: a calendar
window in about 55 ms and 4 MiB, against about 110 ms and 15 MiB for WinUI and 140 ms and
10 MiB for GPUI. The Settings page gave the same order. The numbers only compare the three
with each other.

**Rejected.**

- `windows-reactor` (WinUI 3): slower, more memory, and needs the Windows App Runtime (or
  a 24.8 MB download).
- GPUI: slower, about 370 more packages and a program about 6 MB larger, and it ignores
  high contrast.
- The Windows month control (`SysMonthCal32`), judged from
  [its documentation](https://learn.microsoft.com/en-us/windows/win32/controls/month-calendar-controls)
  and not tried: no documented dark mode or ISO 8601 setting (week numbers are given as
  1–52), Home and End go to the ends of the month and not of the week, and its names follow
  the user's locale.
- AccessKit: a new dependency, whose Windows adapter also brings the `windows` crate and a
  second `windows-core`.
- A calendar for the mouse only.
- Restyled standard dialog controls: dark mode and the Windows 11 look need most of them
  owner-drawn.
- Text fields of our own: accents, Asian input, selection, undo and the clipboard are a lot
  to rebuild.
- A separate Settings process: nothing heavy is loaded that would justify it.

## The calendar's focus, failure and lifetime

**Decided.** The pop-up asks for the focus when it opens. If Windows refuses, it stays open
without the keyboard. If it cannot be created or drawn, the Windows calendar opens instead.
Its window exists only while it is open; some memory stays in use after the first time.

**Why.** A click has to show the calendar that was chosen, and a broken pop-up does not
block the Windows clock. A feature that is rarely open should cost nothing until it is
used.

**Rejected.**

- Closing it and opening the Windows calendar when the focus is refused.
- A pop-up that never takes the focus, like the clock: the keyboard would not work.
- Forcing the focus with synthetic input or attached input queues: it works around a rule
  that protects what the user is typing in.
- On a failure: hiding every clock (which is for a Win+N that cannot be sent), only logging
  it (the click would seem to do nothing) or a notification (the Windows calendar already
  shows that something happened).
- A hidden window kept for reopening, or one created at startup.
- A separate process to give all memory back: it opens slower.

## The tooltip is the Windows control

**Decided.** The clock's [tooltip](design/interaction.md#tooltip) is the plain Windows
tooltip control, not a window that the app draws.

**Why.** The control watches the pointer itself and handles the hover delay, leaving and
clicks, so nothing runs while the pointer is elsewhere and there is no drawing code to
keep.

**Rejected.** A pop-up of our own, which would need pointer tracking, timers and drawing
for one or two lines of text.

## Time zone rules stay with Windows

**Decided.** For a [second time zone](design/state-and-scheduling.md#a-second-time-zone),
`clock-windows` asks Windows for that zone's time and passes a second reading of the same
instant to `clock-core`, which holds no zone rules. One second zone, saved by its Windows
key name.

**Why.** Windows has the daylight saving rules of each year and gets their updates. A fixed
hour offset (`w+5`) is wrong for part of the year and cannot express half hours. The core
stays platform independent, with the same value type as for local time.

**Rejected.**

- A time zone database in the app or in `clock-core`: shipped data that goes out of date
  between releases.
- A list of zones: one extra zone covers the need.

## Day and month names come from Windows

**Decided.** Day, month and AM/PM names are English, or, when the user turns it on, those of
the Windows [regional format](../crates/clock-core/FORMAT.md#day-and-month-names). The rest
of the app stays English.

**Why.** Windows already has the names of every region, including the form a month takes
beside a day number. The regional format, not the display language, is what the Windows
clock's date follows. Off by default, so that no clock changes after an update.

**Rejected.** Translation tables in this repository, and a new dependency for them.
