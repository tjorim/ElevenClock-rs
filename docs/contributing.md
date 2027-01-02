# Contributing to ElevenClock-rs

Open pull requests against `main`.

## Toolchains and commands

Rust 2024 on current **stable**, with rustfmt and Clippy; no toolchain is pinned. Raise the
workspace `rust-version` when you move to a newer stable. Run from the repository root. The
workspace's default member is `clock-app` (a bare `cargo run --locked` starts it), so use
`--workspace` or `-p` for the rest. Windows development needs the MSVC toolchain and the
Windows SDK resource compiler.

```sh
cargo fmt --all --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```

On Linux, type-check and lint the Windows-only code (install the target with rustup). It
cannot be executed, and `--workspace --all-targets` fails for this target because
Criterion's `alloca` needs MSVC:

```sh
cargo clippy -p clock-windows -p clock-app -p clock-launcher -p blurt -p slickclock --all-targets --target x86_64-pc-windows-msvc --locked -- -D warnings
```

On Windows, also run:

```sh
cargo check --workspace --all-targets --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo test --workspace --doc --locked
cargo build -p clock-app --release --target x86_64-pc-windows-msvc --locked
```

Release builds need a Windows host, so that resources cannot be silently left out. The
tests open windows that take focus. Exit the original ElevenClock before running the app:
two overlay apps cannot share a taskbar.

Real Win32 and COM behavior is verified by [`rust-ci.yml`](../.github/workflows/rust-ci.yml)
and the desktop checks in
[`runtime-lifecycle.yml`](../.github/workflows/runtime-lifecycle.yml) (x64, ARM64 and x64 on
ARM64; screenshots and results are artifacts). Hosted runners are not a native Windows 11
x64 PC, and one display is not a mixed-DPI setup.

Build either companion executable on Windows with `cargo build --locked --profile small -p blurt`
or `cargo build --locked --profile small -p slickclock`. The command bar smoke test takes
both executables and uses a disposable Windows account. It checks migration, forwarding
between hosts and the native windows each host opens.

## Win32 bindings

The clock uses generated bindings. Add the name (`Windows.Win32.<Name>`) to
`crates/clock-windows/bindings.txt`, run `cargo run -p clock-bindgen --locked` and commit the
result; CI fails when it is stale.

- COM interfaces list only the methods called (`Windows.Win32.IFoo::{A, B}`), inherited ones
  on the interface that declares them. An interface that is only referenced gets no methods.
- Constants are plain integers (`#define` values are `i32`); cast where an API takes `u32`.
- A `match` on a message needs the constant in scope, or the arm silently binds a variable.
- UIAutomationCore.dll exports, UIA ids and Known Folder GUIDs are not in the metadata; they
  are hand-written in `clock-windows/src/bindings.rs`.

## Website and documentation

Every page is for one reader: someone who uses the app, an administrator or a developer.

- **Say which reader a page is for**, in its first lines, and write for that reader. Users are
  not technical: task by task, short sentences, the names as they are on screen.
- **Write why, not what.** Record the reasons, the limits and what is surprising.
- **Don't describe what the code or a test already says.** A list of names or values that a
  test pins down only goes out of date.

Pages for users and administrators are on the website; developer pages are read on GitHub
only and are listed in [developers.md](developers.md). To add a website page, list it in
`site/lib/paths.mjs` and `site/lib/nav.mjs`. Write links the way GitHub resolves them. A
decision with lasting consequences goes into [decisions.md](decisions.md).

Check with `pnpm install --frozen-lockfile && pnpm test && pnpm run build && pnpm run
check:site`; the rest is in [website development](../site/README.md).

### Screenshots

The pictures in `docs/design/images` come from the release app on Windows 11. To take them
again, run the **Documentation screenshots** workflow by hand
([`screenshots.yml`](../.github/workflows/screenshots.yml)); for a release, give the version
that the app should show. Download the `documentation-screenshots` artifact, look at every
picture and copy the folders in `screenshots/` over `docs/design/images/`. The script
([`capture-docs-screenshots.ps1`](../scripts/capture-docs-screenshots.ps1)) fixes the sizes;
when one changes, change it on the website's landing page too. The pictures show the date
of the run.

## Boundaries and ownership

Clock dependencies go app → windows → core and app → core. The
[managed launcher](design/managed-launcher.md) goes launcher → windows → core. Core has no
Windows crate, only [`time` values](decisions.md#date-and-time-values). App and core
forbid unsafe, and `clock-windows` owns the clock FFI. SlickClock hosts `clock-windows` and
`blurt`. Blurt owns the shared command bar and notes, with its own Win32 interface.
On Linux the application binaries are build stubs.

The [`window-controls`](../crates/window-controls) crate owns portable control rows,
dropdown behavior, colors and drawing commands. Keep page identities, preference rules
and native window ownership with the application that uses those controls.

- Discovery owns snapshot validation: a clock rect means **proven clock-only bounds**, with
  a nonzero DPI, inside the taskbar and monitor, excluding neighboring controls. Unknown
  visibility or geometry must not produce an overlay.
- [Discovery](design/discovery.md) is blocking work in a separate helper process and never
  runs in a callback. UIA objects stay in the helper.
- Discovery responses and overlay effects carry the `ShellGeneration`; stale ones are
  discarded. Monitor and taskbar IDs are process-local, never raw handles or persisted IDs.
- Native handles and COM pointers never cross worker channels. Window callbacks
  store no borrowed state and never unwind across FFI; wrap a new UI-thread callback body in
  `ui_guard::run`. Custom owned handles need RAII, an explicit disposal order and UI-thread
  affinity. Shared `LoadIcon` resources are not destroyed.
- Resources are linked into the app binary, not an intermediate library. Keep `asInvoker`
  and per-monitor DPI-v2.
- ElevenClock-rs packages contain the `clock-app` release executable. The managed ZIP
  also carries the `clock-launcher` release executable. Blurt and SlickClock have their
  own development artifacts. Keep tests, examples, probes and debug binaries out of the
  installer and support flows.
- Changes to shared interfaces need coordinated review before dependent work.

## Extending settings and actions

Link the design page and the verification evidence in the pull request.

- Put user preferences and format rules in `clock-core`; draft validation, availability,
  messages and Apply rules in `settings_model`; then add the control to a page of
  `settings_window`.
  OS-owned settings such as login startup stay in their own module, outside the preference
  file.
- Model clock policy as state, events and effects in the reducer, and route user actions
  through `interaction` and `Runtime`.
- Blocking work other than discovery needs an explicit ownership, cancellation and shutdown
  design. No callback I/O, no unbounded queues.
- Define behavior during pause, lock, Explorer restart, stale discovery and failed
  rendering; keep the Windows-clock fallback. Say whether it creates timers, hooks or
  background work.
- Keep user names, paths and window titles out of diagnostics and logs, and extend the
  redaction cases when output changes.
- For saved data, follow the [compatibility and fixture
  policy](design/preferences.md#compatibility-and-retained-fixtures). Save before publishing;
  keep the draft and the original data on failure.
- Add portable tests at the policy boundary, with changed and unchanged inputs for caches.
  For native changes, lint the Windows target and get Windows CI evidence. Check new controls
  with a keyboard and a screen reader.
- Heavyweight or network features need the
  [dependency, privacy and lifecycle decision](dependencies.md#optional-features) first.

The [action audit](design/settings.md#action-audit) records the shared entry points. Add an
abstraction only when it removes a duplicated policy.

## Performance and resource guards

Two kinds of evidence, never substituted for each other.

**Synthetic guards** run in normal CI and count work (measurements, sampling sweeps, paints,
discovery requests), not time: `runtime/tests.rs` ("Performance guards") and
`clock-core/tests/state.rs`. A new cache or throttle needs a guard that fails when it is
removed and one that fails when it keeps a stale answer. Never cache a failed or unavailable
measurement as a success. The `cargo bench` targets are informative only and gate nothing;
compare before and after on one machine.

**Measured evidence** from a real Windows desktop is needed for a change that affects
wakeups, discovery, recovery, working set or native resources. On a release build, once on
`main` and once on the branch:

1. Run one instance and pick the format in Settings; use the three formats of
   [tested configurations](tested-configurations.md#resource-use) when cadence can change.
2. `./scripts/measure-rust-resources.ps1 -DurationSeconds 600 -IntervalSeconds 10 -Label
   <name> -Workload '<format and what you did>'`. Growth over the run is a finding; the
   total-machine CPU figure only compares two runs on one machine.
3. The script cannot see timer wakes or hooks. Discovery shows as helper processes in the
   `-processes.csv` file and `processesStarted`; a helper between two samples is missed, so
   use `-IntervalSeconds 1` to count them. Check that no new timer fires while nothing
   changes ([the existing ones](design/lifecycle.md#fallback-polling-rates-and-timers)).
4. For recovery or native-resource changes, also run
   `./scripts/test-rust-lifecycle.ps1 -ObserveOverlays` and record the overlay recovery
   times.
5. Put numbers, machine and build in the pull request. Update tested configurations only
   when the reference figures change.

### Comparing releases

The [Windows release performance workflow](../.github/workflows/release-performance.yml)
records a hosted x64 sample at release tags and can be run on demand for a branch. Its
summary and artifact hold the commit, executable hashes and sizes, startup time, idle
CPU use and peak private working set. Run comparisons on the same Windows image and
build profiles. Use a physical Windows machine for a reference measurement.

On native x64 Windows, build ElevenClock-rs with `--release` and Blurt and SlickClock
with `--profile small`, using the static CRT for all three as CI does. Run
`scripts/test-rust-release-performance.ps1` from PowerShell 7 on a disposable account,
passing the three executable paths and `-DisposableAccount`. Keep the Windows taskbar
visible and choose the same display and clock configuration for both measurements.

Startup ends when the enabled clock and bar windows appear. With both components off it
ends when the SlickClock tray host appears. Each case waits three seconds before sampling
idle, and the script records errors or early exits in the same report. Hosted startup
figures include the runner's desktop and scheduling delays.

## Tests with side effects

- The real-clipboard tests overwrite the clipboard (and restore it), so they are ignored:
  `cargo test -p clock-windows --test clipboard_native --locked -- --ignored --test-threads=1`
- `scripts/test-rust-settings.ps1` saves, clears and restores the current user's real
  `ElevenClockRust` Run value.
- `scripts/test-rust-update-policy.ps1` writes the real `HKLM` policy: use a disposable
  machine.
- The `overlay_evidence` example has private experimental FFI and changes display scaling in
  its harness; it is never an installed artifact.

For support output, change the wording of the report freely but keep the
[privacy rules](design/diagnostics.md#privacy). For startup code, only an explicit user
action writes, and only [the app's own value](design/startup.md#the-owned-registry-value).
