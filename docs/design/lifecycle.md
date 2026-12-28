# Runtime, monitors and Explorer recovery

`runtime::Runtime<P>` is the one coordinator between the platform and the core reducer;
`runtime/native.rs` is the real platform, with one UI thread, a hidden host window,
`SetTimer` one-shots and WinEvent hooks. Callbacks only queue. The behavior is pinned by
`runtime/tests.rs` on a scripted platform.

There is no support gate: the discovered clock candidate places the clock after geometric
validation. A failed, late or stale discovery fails closed to an empty batch, which removes
the overlays and leaves the Windows clock. Explorer is never modified, injected into or
parented to.

## Fallback polling rates and timers

Events (window messages, WinEvents, session notifications) are hints that can be missed, so
a cheap recovery poll stands behind them. The timers, all one-shots:

| Timer | When |
| --- | --- |
| Recovery poll, 2 s | Always. Shell identity (PID and creation time), then one observation per taskbar |
| Transition poll, 100 ms, a bounded number | After a taskbar WinEvent, while it animates |
| Topology settle, 250 ms, and discovery backoff up to 60 s | While a discovery is due |
| Clock | At the next local second or minute boundary |
| [Tooltip](interaction.md#tooltip) | Only while one is on screen |
| [Update check](../adr/0003-update-checks.md) | Only with automatic checks on |

Clock ticks never postpone a poll, and nothing runs at a high frequency. Do not add a timer
that fires while nothing has changed. Explorer creates a secondary taskbar late, at times
without an event, so each poll also compares the taskbar windows with the last discovery.
A visible clock that stays unverified gets only a few retries: an unsupported layout must
not cause an endless discovery loop.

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

## Found on Windows

`tests/uia_lifetime.rs` records HRESULTs for a hung, a killed and a healthy UI Automation
provider and for Explorer killed mid-call. It shaped the design:

- A call in flight when the shell dies is **not** guaranteed to fail (one returned `S_OK`),
  so a late or successful-looking helper result is never trusted: only the generation and
  shell-identity check and the helper deadline are.
- Retained elements fail with `0x80040201`, so none is kept across a generation.
- On the hosted Server image Windows did not restart the shell after `taskkill`; the test
  started `explorer.exe` itself. That proves correlation and stale objects, not Windows' own
  auto-restart timing.

`tests/discovery_worker.rs` supervises a fixture process, not a UI Automation provider.
Overlay visibility, z-order and DPI need the desktop checks.

## Known limitations

- A failed overlay creation is reported, but the reducer keeps its view of that overlay
  until the retry, the next Explorer loss or a topology change.
- A DPI or monitor change releases the old cover at once, before discovery finishes.
- Auto-hide detection is a heuristic: partly off the monitor means hidden, fully on it but
  different means moved.
- Parked taskbars count as hidden even at their discovered rectangle, and offscreen clock
  candidates are rejected.
