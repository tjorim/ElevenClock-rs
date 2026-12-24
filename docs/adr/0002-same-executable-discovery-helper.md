# ADR 0002: same-executable discovery helper for the app runtime

Date: 2026-10-14. Amends [ADR 0001](0001-taskbar-discovery.md).

## Decision

Blocking shell and UI Automation work runs in a short-lived *helper process* that is
the app's own executable started with one private marker (`--elevenclock-rs-discovery-helper
<generation>`, parsed only by `instance::Role`). The app never calls UIA or enumerates
Explorer's children on its UI thread, and never claims a COM call can be cancelled:
the only cancellation is terminating the process and observing its exit.

Why the same executable: the embedded per-monitor-v2 manifest (rectangles are wrong
without it) and the exact build already ship; no second binary or installer entry is
needed. Why a marker rather than a mode flag in the environment: a marker is visible
in the process list and cannot be inherited by accident into unrelated children.

## Activation (what makes the marker safe)

1. The role is chosen before any single-instance or UI work, so a helper never takes
   the instance mutex, opens Settings, or touches preferences.
2. The helper does nothing until it reads one of two exact handshake lines
   (`go:native`, `go:uia`) from stdin. The parent writes it only **after**
   assigning the process to a kill-on-close, one-process Windows job. Parent loss
   before assignment is EOF, and EOF exits without native work. Running the marker by
   hand (it is not a user command, is not documented for users and prints nothing)
   therefore reads no handshake and exits with code 2.
3. The helper re-checks per-monitor-v2 awareness and exits otherwise (code 3).
4. Output is one JSON report, preceded by a newline per stage reached (JSON ignores
   them), on a stdout redirected to a parent-created `create_new` temporary file. The
   report is read only after observed exit, capped at 256 KiB and removed on every
   path; diagnostics alone peek at the first bytes of a helper about to be stopped. No HWND, `HMONITOR` or COM pointer crosses the boundary as a
   capability; the report's `hwnd` field is a hint the UI thread revalidates (class,
   owning process) before every use.

## Lifetime rules (all covered by tests)

* One persistent worker thread, one helper at a time, one coalesced pending request.
* Deadline 5 s including serialization and exit. Expiry, a superseding generation or
  shutdown terminates the helper; the replacement starts only after exit is observed.
* Exit not observed within 1 s puts discovery on hold: the worker reports
  `TeardownFailed`, keeps the helper and its job, and the runtime removes every
  overlay. No helper starts until that exit is observed, however long it takes. The
  worker then reports `TeardownDelayed` and the runtime retries with its usual backoff.
* Generation and shell identity (PID + process creation time) must still match when a
  report is delivered; stale, malformed, oversized or foreign-schema output is
  rejected as a whole.
* Process exit (any path) closes the job, which kills a surviving helper.

## Discovery mode

The handshake also selects the helper's discovery mode. The parent always requests
`go:uia`, so the UIA inventory runs and the clock candidate may supply a
clock rectangle after geometric validation; the parent decides, never the helper. The `go:native` mode (no UIA, no COM) remains for supervision tests whose
fixture process cannot run UIA. There is no build flag or runtime gate.

## Residual risks and review points

* The marker is discoverable. Its only effect without the parent's handshake is exit.
* A helper that ignores termination would be a kernel/AV problem; the design waits
  rather than accumulate, and kill-on-close bounds it by the parent's lifetime.
* Temporary files live in the per-user temp directory under a PID-prefixed name; a
  crash can leave one file (not data of value). A startup sweep is not implemented.
* A blocked provider is exercised through a controlled window whose UI thread does
  not pump messages. Explorer is deliberately suspended to hold a UIA call in
  flight before termination; this is not a naturally occurring Explorer hang.

## Measured COM behaviour

Measured by `tests/uia_lifetime.rs` on hosted Server 2025 x64 and Windows 11 ARM64
(native and emulated x64):

* The production inventory against the blocked window reached the test's 4 s
  deadline in 4.015–4.018 s; one helper was spawned and its exit observed on each
  target. This supports process termination as the bound, not a COM timeout.
  The runtime's 5 s deadline and 1 s teardown limit are unchanged.
* Terminating the controlled provider during `ElementFromHandle` returned `S_OK`
  on all three targets. A successful HRESULT cannot establish provider liveness.
* Explorer calls held for 507–508 ms returned `0x8000FFFF` after termination;
  retained-object calls failed with `0x80040201`. Fresh clients recovered against
  a different shell identity. Keep generation and shell-identity validation even
  when a call succeeds; never reuse COM objects across a generation.
* All three hosted shells needed the harness's manual Explorer start after its
  45 s observation window, so these results say nothing about automatic shell
  restart timing.

No lifetime assumption or timeout needed changing from these measurements.
