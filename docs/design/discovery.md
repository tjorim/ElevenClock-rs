# Finding the taskbar clock

For developers. Why discovery works this way is in
[decisions](../decisions.md#finding-the-taskbar-clock). This page holds the rules and what
was measured on Windows. The code is in `clock-windows::taskbar`.

## Identifying the clock

A Windows 11 taskbar may show its clock as native child windows, through UI Automation, or
in a subtree whose bounds also hold the notification and Show Desktop buttons.

- Only properties that do not depend on the language count. Discovery never reads a
  localized `Name`, never invokes a control, never changes Explorer and never derives a
  clock slot from offsets. What makes a candidate is in `taskbar/candidate.rs`.
- **Fail closed.** A candidate needs geometric validation against a complete inventory of
  its neighbors. A missing rectangle, an incomplete or truncated inventory, a provider
  error, a changed shell, geometry, DPI or layout, or a missed deadline gives no clock
  rectangle, and the Windows clock is left alone.
- Inventories are bounded: 2,048 native children, and 2,048 UI Automation elements to a
  depth of 64. The report is capped at 256 KiB. Reaching a bound fails closed.
- Every step to the next UI Automation element brings that element's properties along,
  since each question on its own is a round trip to Explorer. One request for the whole
  tree would need fewer still, but could not stop at a bound, and a part of the tree that
  it missed might not show as an error.
- A shell is identified by its process ID **and** creation time, since Windows reuses IDs.
  It is checked before and after discovery, and again when the report is delivered.
- The shell is the process that owns the first `Shell_TrayWnd` window, whichever program
  that is. Only its taskbars count, in the report and in the app's own check for new or
  removed taskbars. Other programs can have windows of the same classes. If the two counted
  differently, the app would start a helper on every check.
- Taskbars are found by window class with `FindWindowExW`, never with `EnumWindows`. On a
  hosted Windows 11 desktop `EnumWindows` left out a visible taskbar. It also means a
  question to every window of every program, on a check that runs every two seconds.

## The helper process

The app never calls UI Automation or walks Explorer's children on its UI thread. It starts
its own executable with `--elevenclock-rs-discovery-helper <generation>`, which only
`instance::Role` parses.

- The role is chosen before any single-instance or UI work: a helper never takes the
  instance mutex, opens Settings or touches preferences.
- The helper does nothing until it reads one of two handshake lines from stdin, `go:uia`
  or `go:native` (no UI Automation or COM, for supervision tests). The parent writes it only
  **after** it has put the process in a kill-on-close job with a limit of one process. The
  app always sends `go:uia`; there is no build flag or run-time switch.
- Losing the parent before that gives EOF, and the helper exits without native work. So
  running the marker by hand does nothing. It is not a user command.
- The helper exits if it is not per-monitor-v2 DPI aware.
- COM is initialized multithreaded, and used and released on the helper's main thread. Only
  plain values are serialized. No `HWND`, `HMONITOR` or COM pointer crosses as a
  capability: the report's window handle is a hint that the UI thread checks again (class
  and owning process) before every use.
- The report goes to a new temporary file that the parent creates. It is read only after
  the exit is observed, and removed on every path. Only diagnostics look earlier, at how far
  a helper got before it is stopped.

## Supervision

The rules are pinned by `taskbar/worker.rs` and `tests/discovery_worker.rs`.

- One worker thread, one helper at a time, one coalesced pending request. A new request
  replaces the pending one and invalidates the running one's result. No application
  callback or UI thread runs discovery.
- The deadline (5 s) covers discovery, release, serialization and exit. At the deadline, on
  a newer generation or on shutdown the helper is terminated, and a replacement starts only
  after its exit is observed. These are polling deadlines, not proof that COM was cancelled.
- An exit that is not observed within 1 s puts discovery on hold. The worker reports
  `TeardownFailed`, keeps the helper and its job, and the runtime removes every clock.
  Nothing starts until the exit is observed, however long that takes. Then the worker
  reports `TeardownDelayed` and the runtime retries with its usual backoff. A helper that
  ignores termination would be a kernel or antivirus problem, and the job bounds it by the
  parent's lifetime.
- A report that is stale, malformed, oversized or of another schema is rejected as a whole.
- A crash can leave a temporary file. The app removes those older than a day when it starts.

## Measured on Windows

`tests/uia_lifetime.rs` records what happens with a hung, a killed and a healthy UI
Automation provider, and with Explorer killed during a call. These values are from Server
2025 x64 and Windows 11 ARM64 (native and emulated x64), on hosted runners.

- The production inventory against a window that does not pump messages reached the test's
  4 s deadline after 4.015–4.018 s. One helper was started and its exit observed. Process
  termination is the bound, not a COM timeout.
- A call in flight when its provider dies is **not** bound to fail: terminating the provider
  during `ElementFromHandle` returned `S_OK` on all three. A successful result says nothing
  about the provider being alive.
- Explorer calls held for about half a second returned `0x8000FFFF` after termination. The
  test suspended Explorer to hold them, so this was not a natural hang.
  Calls on retained objects failed with `0x80040201`. New clients recovered, against
  another shell identity.

So the generation check, the shell identity check and the deadline decide what is trusted,
also after a successful call, and no COM object is reused across a generation.

On these hosted images Windows did not restart the shell after Explorer was killed; the
test started it. The results say nothing about when Windows restarts Explorer by itself.
`tests/discovery_worker.rs` supervises a fixture process, not a UI Automation provider.
Visibility, z-order and DPI of the clock need the desktop checks.
