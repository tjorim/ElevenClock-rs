# Finding the taskbar clock

For developers. Why discovery works this way is in
[ADR 0001 and ADR 0002](../decisions.md#adr-0001-and-adr-0002-finding-the-taskbar-clock);
this page holds the rules and what was measured on Windows. The code is in
`clock-windows::taskbar`.

## Identifying the clock

A Windows 11 taskbar may expose its clock as native children, through UI Automation, or in
a subtree whose bounds also include notification and Show Desktop buttons.

- Only locale-independent properties count. Discovery never reads a localized `Name`, never
  invokes a control, never alters Explorer and never derives a clock slot from offsets.
- **Fail closed.** A candidate needs geometric validation against a complete inventory of
  the neighboring buttons. A missing rectangle, an incomplete or truncated inventory, a
  provider error, a changed shell, geometry or topology, or a missed deadline gives no
  clock rectangle, and the Windows clock is left alone.
- Inventories are bounded: 2,048 native children, 2,048 UI Automation elements to a depth
  of 64, and a report of 256 KiB. Reaching a bound fails closed.
- Shell identity is the process ID **and** its creation time, since IDs are reused. It is
  checked before and after discovery, and again when the report is delivered.

## The helper process

The app never calls UI Automation or walks Explorer's children on its UI thread. It starts
its own executable with `--elevenclock-rs-discovery-helper <generation>`, which only
`instance::Role` parses.

- The role is chosen before any single-instance or UI work: a helper never takes the
  instance mutex, opens Settings or touches preferences.
- The helper does nothing until it reads one of two handshake lines from stdin, `go:uia`
  or `go:native` (no UI Automation or COM, for supervision tests). The parent writes it
  only **after** it has put the process in a kill-on-close job with a limit of one process.
  The app always sends `go:uia`.
- Losing the parent before that gives EOF, and the helper exits without native work. So
  running the marker by hand does nothing; it is not a user command.
- COM is initialized multithreaded and used and released on the helper's main thread.
  Only plain values are serialized. No `HWND`, `HMONITOR` or COM pointer crosses as a
  capability: the report's window handle is a hint that the UI thread checks again (class
  and owning process) before every use.
- The report goes to a new temporary file that the parent creates. It is read only after
  the exit is observed, with a size cap, and removed on every path. Only diagnostics peek
  earlier, at how far a helper got before it is stopped.

There is no build flag or run-time gate that turns discovery through UI Automation off.

## Supervision

`tests/discovery_worker.rs` and the worker's own tests pin these rules.

- One worker thread, one helper at a time, one coalesced pending request. No application
  callback or UI thread runs discovery.
- The deadline (5 s) covers discovery, serialization and exit. At the deadline, on a newer
  generation or on shutdown the helper is terminated, and a replacement starts only after
  its exit is observed. These are polling deadlines, not proof that COM was cancelled.
- An exit that is not observed within 1 s puts discovery on hold. The worker reports
  `TeardownFailed`, keeps the helper and its job, and the runtime removes every overlay.
  Nothing starts until the exit is observed, however long that takes. Then the worker
  reports `TeardownDelayed` and the runtime retries with its usual backoff. A helper that
  ignores termination would be a kernel or antivirus problem, and the job bounds it by the
  parent's lifetime.
- A report that is stale, malformed, oversized or of another schema is rejected as a whole.
- A crash can leave a temporary file. The app removes such files that are a day old when
  it starts.

## Measured on Windows

`tests/uia_lifetime.rs` records the results for a hung, a killed and a healthy UI Automation
provider and for Explorer killed during a call. The values below are from Server 2025 x64
and Windows 11 ARM64 (native and emulated x64), on hosted runners.

- The production inventory against a window that does not pump messages reached the test's
  4 s deadline after 4.015–4.018 s. One helper was started and its exit observed. Process
  termination is the bound, not a COM timeout.
- A call in flight when its provider dies is **not** guaranteed to fail: terminating the
  provider during `ElementFromHandle` returned `S_OK` on all three. A successful result
  says nothing about the provider being alive.
- Explorer calls held for about half a second returned `0x8000FFFF` after termination.
  Calls on retained objects failed with `0x80040201`. New clients recovered, against
  another shell identity.

So the generation and shell-identity checks and the deadline decide what is trusted, also
after a successful call, and no COM object is reused across a generation.

On these hosted images Windows did not restart the shell after Explorer was killed; the
harness started it. The results prove correlation and stale objects, not when Windows
restarts Explorer by itself. `tests/discovery_worker.rs` supervises a fixture process, not
a UI Automation provider. Overlay visibility, z-order and DPI need the desktop checks.
