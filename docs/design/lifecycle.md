# Runtime, monitors and Explorer recovery

`runtime::Runtime<P>` is the one coordinator between the platform and the core reducer;
`runtime/native.rs` is the real platform, with one UI thread, a hidden host window,
`SetTimer` one-shots and WinEvent hooks. Callbacks only queue. The behavior is pinned by
`runtime/tests.rs` on a scripted platform.

There is no support gate: the discovered clock candidate places the clock after geometric
validation ([discovery](discovery.md)). A failed, late or stale discovery fails closed to
an empty batch, which removes the overlays and leaves the Windows clock. Explorer is never modified, injected into or
parented to.

## Fallback polling rates and timers

Events (window messages, WinEvents, session notifications) are hints that can be missed, so
a cheap recovery poll stands behind them. The timers, all one-shots:

| Timer | When |
| --- | --- |
| Recovery poll, 2 s | Always. Shell identity (PID and creation time), then one observation per taskbar. 60 s while the session is locked |
| Transition poll, 100 ms, a bounded number | After a taskbar WinEvent, while it animates, and after Explorer reports that a full-screen window came or went |
| Topology settle, 250 ms, and discovery backoff up to 60 s | While a discovery is due |
| Clock | At the next local second or minute boundary. Not while the session is locked |
| [Tooltip](interaction.md#tooltip) | Only while one is on screen |
| [Update check](update-check.md#scheduling-and-saved-state) | Only with automatic checks on |

The hook for windows that move is on only while a taskbar can slide: with auto-hide, or
before the first look at it. Windows reports each step of the pointer over the taskbar with
the same event. A docked taskbar moves only with the work area, which has its own message.

Clock ticks never postpone a poll, and nothing runs at a high frequency. Do not add a timer
that fires while nothing has changed. Explorer creates a secondary taskbar late, at times
without an event, so each poll also compares the taskbar windows with the last discovery.
A visible clock that stays unverified gets only a few retries: an unsupported layout must
not cause an endless discovery loop.

Behind the lock screen nothing is drawn, and unlocking reads the time, the shell and the
taskbars again. The slow poll that is left also asks Windows whether the user is back
(`SHQueryUserNotificationState`), because without the unlock notice the clock would stay
hidden. A wrong "yes" only brings the ordinary timers back. Lock, unlock and resume arm the
poll anew: a wait set before sleep can be over by the runtime's clock and not by the timer's.

## Shutdown and failures

A panic in a UI-thread callback (window procedures, the WinEvent hook) is caught
by `ui_guard::run` and shuts the app down with an error box. The Settings window is the
exception: its failures and panics are logged and close that window only. Callbacks on foreign threads
(WinHTTP, UI Automation) and window enumerations are not wrapped: a panic there aborts
after the panic hook has logged it. The enumerations also run in the discovery helper,
where aborting fails closed. A crash removes the windows, and the kill-on-close job the
helper. Exit drops the update worker without joining a network operation.

## Instances and Settings

Interactive launch opens Settings; `--startup` runs quietly. A second launch calls
`AllowSetForegroundWindow`, posts `WM_SHOW_SETTINGS` to the running host window (found by
class and SID-derived title, with a bounded retry for simultaneous launches) and exits.
Closing Settings destroys only its window; the app quits from **Exit**, a `WM_CLOSE` to the
host or session end.

## Explorer restarts

A discovery result counts only for the shell generation it was asked for, and an Explorer
restart destroys the old clocks. What a dying shell does to calls that are under way is in
[discovery](discovery.md#measured-on-windows).

## Physical Windows recovery check

Use a release build on Windows 11 with a dock and two displays at different scales.
Choose **All displays** and the ElevenClock calendar click action. Start with one
visible overlay on each taskbar. Open the calendar from each clock and check it appears
on the clicked display. Repeat the check after each of these transitions:

- Restart **Windows Explorer** from Task Manager. Watch the Windows clock while Explorer
  and the overlays restart, then check both taskbars.
- Put the computer to sleep with the calendar open. Wake it and sign back in. Check that
  the calendar closes and the overlay shows the current local time.
- Undock, wait for the remaining taskbar to settle, and reconnect the dock. Check that
  both displays get their own overlay again.
- Change the scaling on one display while the clock runs. Check each taskbar for a
  correctly sized overlay and a calendar anchored to that display.

Record the Windows build, dock type, resolution and scaling on each display, and time
from each transition to a usable clock. Record crashes, stale or duplicate overlays and
any display whose native clock did not become available. Repeat with SlickClock as the
running host and press its configured hotkey after each transition to check the bar.

The [hosted lifecycle workflow](../../.github/workflows/runtime-lifecycle.yml) uses the
real taskbar for Explorer restart and display scaling. It exercises suspend and resume
through notifications to the application window. Use the physical check for actual
sleep, docking and mixed-DPI evidence.

## Known limitations

- A failed overlay creation is reported, but the reducer keeps its view of that overlay
  until the retry, the next Explorer loss or a topology change.
- A DPI or monitor change releases the old cover at once, before discovery finishes.
- Auto-hide detection is a heuristic: partly off the monitor means hidden, fully on it but
  different means moved.
- Parked taskbars count as hidden even at their discovered rectangle, and offscreen clock
  candidates are rejected.
