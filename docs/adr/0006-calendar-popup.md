# ADR 0006: the calendar pop-up is drawn by the app

Date: 2026-12-27. Status: **Accepted**. Decision for
[#240](https://github.com/tjorim/ElevenClock-rs/issues/240), part of
[#239](https://github.com/tjorim/ElevenClock-rs/issues/239). It is a click
action in Settings; [interaction.md](../design/interaction.md) describes how it behaves.

| Decision | |
| --- | --- |
| Drawing | Our own Win32, DirectWrite and Direct2D code. No UI library, no new dependencies, performance first |
| Windows month control | Not used, and not tried first |
| Screen reader | Our own UI Automation code, without AccessKit |
| Windows refuses the focus | The pop-up stays open without the keyboard |
| The pop-up cannot be created or drawn | The Windows calendar opens instead |
| Lifetime | Created on open, released on close. A little memory staying in use after the first open is accepted |
| Opening time | Under 50 ms, measured from the click on a real PC |

## Context

The pop-up shows one month with ISO week numbers, Monday first, as an optional click
action. The Windows calendar stays the default. It is the app's first window near the
taskbar that takes focus and holds many interactive elements.

[#251](https://github.com/tjorim/ElevenClock-rs/pull/251) built the same proof of concept
three ways: our own renderer, GPUI and WinUI 3 through `windows-reactor`. CI ran them on
Windows 11 ARM64 and Server 2025 x64. Pairs below are ARM64 / x64, from the
[first run](https://github.com/tjorim/ElevenClock-rs/actions/runs/52074837307). These are
shared virtual machines, so the numbers only compare the versions with each other.

| | Own renderer | GPUI | `windows-reactor` |
| --- | --- | --- | --- |
| Program, compressed | 0.11 / 0.11 MB | 6.2 / 6.5 MB | 1.05 / 1.07 MB plus the runtime |
| Window visible, median | 52 / 55 ms | 140 / 132 ms | 112 / 108 ms |
| Private working set, open | 3.9 / 4.1 MiB | 9.8 / 8.3 MiB | 14.5 / 16.2 MiB |
| Private working set, closed after 2 opens | 4.1 / 4.2 MiB | 13.8 / 13.5 MiB | 6.9 / 8.1 MiB |
| The same after 22 opens | 4.2 / 4.9 MiB | 13.9 / 19.9 MiB | 8.8 / 10.9 MiB |
| Idle CPU, share of one core | 0% / 0% | 0.16% / 0.62% | 0% / 0% |
| Named elements for a screen reader | 0 | 46 | 105 |
| Packages in the build | 28 | 396 | 37 |

The `windows-reactor` event loop ends with its last window, so its "closed" memory was not
measured in the same state as the other two. A second run gave the same ranking.

## Drawing

Draw the grid, header and buttons with DirectWrite and Direct2D, sharing the clock's
renderer. ISO weeks and Monday first come from `clock-core`, and every color and
measurement is ours. The proof of concept drew light and dark.

* **`windows-reactor`**: rejected. Slower, more memory, and needs the Windows App Runtime.
* **GPUI**: rejected. Slowest to show, a much larger program and about 370 more packages.
* **Windows month control (`SysMonthCal32`)**: rejected without trying it. The
  following comes from reading Microsoft's documentation, not from testing.
  * Monday first can be set with
    [`MCM_SETFIRSTDAYOFWEEK`](https://learn.microsoft.com/en-us/windows/win32/controls/mcm-setfirstdayofweek)
    (0 is Monday).
  * [`MCS_WEEKNUMBERS`](https://learn.microsoft.com/en-us/windows/win32/controls/month-calendar-control-styles)
    shows week numbers, where week 1 is the first with at least four days. With Monday
    first that is the ISO rule. The page does not name ISO 8601, offers no setting for the
    rule and gives the range as 1-52, although ISO years can have week 53.
  * No dark mode is documented for the control. With visual styles on,
    [`MCM_SETCOLOR`](https://learn.microsoft.com/en-us/windows/win32/controls/mcm-setcolor)
    changes only the background between months.
  * [Its own keys](https://learn.microsoft.com/en-us/windows/win32/controls/month-calendar-controls)
    differ from [#243](https://github.com/tjorim/ElevenClock-rs/issues/243): Home and End
    go to the first and last day of the month, not the week. Its names come from the user's
    locale, while the clock uses English.

  The control would bring keyboard handling and probably most screen-reader support, which
  we have to build ourselves. #240 suggested trying it briefly first. The maintainer
  skipped that, because our own version already worked.

## Screen reader

Extend the app's UI Automation code (`accessibility.rs`) with a separate provider for the
calendar: a grid with rows, columns, headers, one selected day, and focus and selection
events. Each day is named by its full date and ISO week. The clock's element does not
change and still raises no events. The existing rules apply: nothing borrowed crosses to
UI Automation's thread, actions are queued to the UI thread, and the provider is
disconnected before its window is destroyed. The calendar is not offered in Settings until
it works with a keyboard and a screen reader
([#243](https://github.com/tjorim/ElevenClock-rs/issues/243)).

* **AccessKit**: rejected. It would save work, but it is a new dependency. Its Windows
  adapter (0.35.3) also brings in the `windows` crate and a second `windows-core` version.
* **Mouse only**: rejected. The proof of concept exposes no named elements today.

## Focus

The overlay still never activates. The pop-up asks for the foreground when it opens, so
the keyboard works, and focus starts on today. It closes on Escape, a click elsewhere or a
second click on the clock. The second click is handled explicitly, because the overlay
does not activate, and must not close and reopen it. Closing with Escape or the clock
returns focus to the window that had it. A click elsewhere leaves focus where the user put
it.

If Windows refuses the foreground, the pop-up stays open without the keyboard. The mouse
works, and a click on the pop-up gives it the keyboard. Until then it gets no deactivation,
so a click elsewhere does not close it; a second click on the clock does.

* **Close it and open the Windows calendar**: rejected by the maintainer. A click
  should show the calendar that was chosen.
* **Never activate, like the overlay**: rejected. The keyboard would not work.
* **Force the foreground** with synthetic input or attached input queues: rejected. It
  works around a rule that protects what the user is typing in.

Tried: the proof of concept took the keyboard when a CI script started it by itself. Keys,
mouse and closing on a click elsewhere worked, with the test script also asking for the
foreground before those checks. **Not tried**: opening after a click on the overlay,
opening after a screen-reader Invoke, and a refusal. Microsoft's
[`SetForegroundWindow` rules](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setforegroundwindow)
allow the process that received the last input event, which suggests a click will work. An
Invoke comes from another process without input to ours, so it may be refused.

## Failure

If the pop-up cannot be created or drawn when it opens, log one line, keep the clock and
open the Windows calendar instead. If it stops drawing later, log it and close it.

* **The current response to a failed calendar action**, hiding every overlay: rejected. It
  protects access to the native clock when sending Win+N fails. A broken pop-up does not
  block that access. If the fallback itself fails, the current response still applies.
* **Only log it**: the click would appear to do nothing.
* **A tray notification**: not needed when the fallback visibly opens a calendar.

## Lifetime

Create the window, its class and its drawing surface on open. Release them on close. No
timer or thread exists for a closed calendar.

* **Keep a hidden window**: might reopen faster, but holds memory and a window for a
  feature that is rarely open.
* **Create it at startup**: every user would pay, including those who never open it.

The proof of concept works this way. In the first run, handles were 201 after both 2 and
22 opens on ARM64, and #242 reports GDI and USER objects flat too. Releasing does not
return all memory: closed after 2 opens it used 4.1 / 4.2 MiB, no less than while open.
So the limit is no growth, not no cost after first use. Freeing everything would need a
separate process, which opens slower.

## Performance limits

| Limit | Evidence so far |
| --- | --- |
| Opens in under 50 ms from the click, on a real PC | 52 / 55 ms in the first run and 40 ms on ARM64 in the second, from process start on virtual machines. From a click in a release build on virtual machines: about 32 ms to the drawn calendar once it was opened before, about 50 to 130 ms the first time, and about 110 ms for the few openings whose first frame Windows drops. Not measured on a PC |
| No CPU use while open and idle | 0% of one core in the proof of concept |
| Adds nothing to the clock's memory until first opened | Not measured: the proof of concept is a separate program |
| Memory does not keep growing over repeated opens | 4.1 to 4.2 MiB on ARM64 and 4.2 to 4.9 MiB on x64, from 2 to 22 opens. Too few opens to tell |

The alternative is no stated limits, which lets later themes and layouts make the pop-up
slower unnoticed. Pull requests that change the calendar would compare against these with
the [measured evidence](../contributing.md#performance-and-resource-guards) procedure. CI
runners are too noisy to enforce times.

## Consequences

* We build and maintain the keyboard and screen-reader support.
* The portable layout, placement and input rules can be tested on any host. The window,
  drawing and UI Automation need Windows tests.
* Before shipping, still **not tried** for the calendar: high contrast, 150% and 200%
  scaling, several displays, Narrator and a real PC. Nor opening from the real clock, or
  closing on lock, Explorer restart or display changes.
