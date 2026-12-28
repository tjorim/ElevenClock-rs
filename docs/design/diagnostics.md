# Support status, Copy diagnostics and local logs

The status wording, report, redaction and Refresh wait are in `clock-windows/src/support.rs`
(golden text and redaction cases in `support/tests.rs`), the log in `logging.rs`. They are
in `clock-windows` because Settings shows the report and the runtime writes the log.

## The Support page

![The Support page, with the status and the report](images/settings/support.png)

Choosing a display is never counted as a problem, and every other status that leaves the
Windows clock showing says why, with one actionable sentence. The result line is a UI
Automation live region, so a screen reader announces it when it changes. **Refresh status** is never
disabled, so the keyboard cannot be stranded on a disabled control.

Refresh asks for the ordinary discovery in the helper process, with its deadline: no UI
Automation runs on the UI thread. The wait for the answer is bounded as well.

## The report

[A real sample](images/diagnostics/sample-report.txt) from a two-display Windows 11 25H2
machine; newer versions add lines. It is plain text for a person, with no schema: the
layout may change and nothing parses it.

- **Second time zone** says only whether a format uses one and whether it can be shown,
  never which zone.
- **Discovery helpers** lists the helpers the app had to terminate, with the stage they had
  reached, and stays after discovery recovers. *While starting* means that process start
  itself was slow (a busy sign-in or security software); *while reading taskbar windows* or
  *during UI Automation*, that Explorer did not answer. A helper that times out returns
  nothing, so what it had read is not in the report.
- Every taskbar lists what discovery saw, accepted or not, so an unknown layout or a wrong
  match can be recognized from a report.
- Helper history and last seen taskbars are in memory only; after a restart the recent log
  lines are what still shows an earlier problem.

### Privacy

- The report is built only from the runtime's `Diagnostics` value and version and OS facts:
  it has no field for a user name, path or window title.
- The tray layout shares only known Windows shell classes and automation IDs, and classes
  in the shell's own `SystemTray.` namespace made of letters and digits. An element that
  holds the time or date, or sits inside the clock button, shows `(unlisted)` in place of
  any other text. UI Automation **Name is never read**, and the app checks what the helper
  returns again.
- Every free text, such as a platform's failure reason, goes through `support::redact`
  before it is written. Log lines are redacted when written and again when quoted.
- There is no telemetry, upload or crash reporter. Copy diagnostics only writes the
  clipboard, on that click; **Report a problem** opens a fixed URL, and the user decides
  what to submit. The only network requests are the update checks of
  [ADR 0003](../adr/0003-update-checks.md), and their diagnostics hold the mode and the
  last result kind, never URLs, responses, addresses or raw network errors.

## Copy diagnostics and the clipboard

The order keeps the old clipboard contents for every failure that can come first: fill the
global memory, then `OpenClipboard` (a few short retries on the UI thread), then
`EmptyClipboard` and `SetClipboardData`. Only when the last call fails are the old
contents lost, because Windows offers no atomic replace; the message then says so.

## Bounded local log

The log is `elevenclock-rs.log` with two rotated files in
`%LOCALAPPDATA%\ElevenClock-rs\logs`, size-bounded. Log what a **state transition** means,
never per tick or repaint. Write errors are swallowed, and only the primary instance logs:
a launch that only signals the running copy, and a failure before there is a primary
instance, leave nothing.

The managed launcher ([ADR 0004](../adr/0004-managed-launcher.md)) writes `launcher.log`
beside the app's files, with the same rotation and redaction, one line per decision and
never a path or user name. Copy diagnostics does not read it.

## Known limits

- Clipboard access can hold the UI thread for about 40 ms, in exchange for an immediate,
  predictable result.
- Taskbar ids in the log are process-local and restart at each Explorer generation.
