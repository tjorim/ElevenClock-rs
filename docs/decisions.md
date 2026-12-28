# Decisions

For developers. Choices that were weighed against real alternatives: what was decided, why,
and what was rejected. How the result works is described in the [design pages](developers.md#design),
which change with the code. An entry changes only when its decision does.

## ADR 0001 and ADR 0002: finding the taskbar clock

**Decided.** The app draws over a clock only when [discovery](design/discovery.md) has
proven where exactly it is, from locale-independent properties. In every other case the
Windows clock is left alone. All blocking shell and UI Automation work runs in a
short-lived helper process: the app's own executable, started with a private marker.

**Why.** A taskbar rectangle or an accessibility button alone is no proof of a clock-only
target: the bell or Show Desktop can be inside it. A blocked UI Automation provider cannot
be cancelled, and nothing shows that `CoCancelCall` or dropping interfaces gives a bounded
teardown; terminating a process does. The same executable already carries the exact build
and the per-monitor-v2 manifest, so there is no second binary or installer entry. A marker
on the command line is visible in the process list and is not inherited by accident.

**Rejected.**

- Guessed fixed slots and localized labels: wrong on other layouts and languages.
- Injection into Explorer.
- Sending UI Automation interfaces across threads.
- Abandoning a blocked thread and starting another, or treating a timeout as COM
  cancellation: blocked threads accumulate and the call is still running.
- A mode flag in the environment: unrelated child processes can inherit it.

## ADR 0003: update checks

**Decided.** The app can ask GitHub Releases whether a newer version exists: on **Check
now**, and daily only after an explicit opt-in. It never downloads or installs. Managed
copies never check, and a machine policy turns checks off. One executable serves all
packages. What is sent is on the [privacy page](privacy.md), the rules are in
[update checks](design/update-check.md).

**Why.** People who installed the app themselves cannot otherwise tell that a release
exists. The clock stays usable offline and without an account. WinHTTP is part of Windows,
so no dependency is added. The request connects directly, so it never sends traffic or
credentials to a proxy the user did not choose for this app.

**Rejected.**

- Checks at startup by default, or a first-run question: the user should ask for network
  traffic.
- Following the system proxy (`WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY`, authentication still
  off). Changing this needs a new decision.
- A separate managed build: run-time rules keep the network unreachable there.
- An HTTP or semantic version crate, or an async runtime: more shipped code for a narrow
  need.
- Downloading or installing updates.

## ADR 0004: managed launcher

**Decided.** For central deployment, a small launcher in the managed ZIP copies the app
from one source to a fixed per-user folder, starts it and exits
([design](design/managed-launcher.md), [guide](managed-deployment.md)). The copy follows the
central version at launch and sign-in only, and a running app is never replaced or
restarted.

**Why.** Run from a share, the app starts slower, is gone off the network, is hard to
replace, falls under other Windows trust rules and has no stable path for sign-in. The
discovery helper (ADR 0002) restarts the same file, so it must be local.

**Rejected.**

- A silent per-user installer in a script, or a managed installer: prompts, a check that
  blocks while the app runs, execution policy, and two installers sharing one AppId.
- A PowerShell launcher: execution policy, a console flash, not testable in CI.
- The app itself as launcher: it would run from the share again.
- A Run value set by administrators: startup in two places.
- A separate managed build without update code.
- Restarting the app for a new version: it interrupts users.
- An administrator's source and destination configuration: the source is where the launcher
  runs from.
- A folder with "managed" in its name: mutual refusal protects the shared folder instead.

## ADR 0005: date library

**Decided.** Date and time values are `time::OffsetDateTime`, with default features off.
The [format language](../crates/clock-core/FORMAT.md) does not use a library formatter:
the project renders each of its directives itself.

**Why.** The previous library is unmaintained and has no patched release
([RUSTSEC-2026-0543](https://rustsec.org/advisories/RUSTSEC-2026-0543)). The clock needs
one value, an instant seen at a UTC offset. `time` has it: a `Copy` type whose equality and
order compare the instant, which the reducer relies on. Because the project owns the text,
a later change of library cannot change what users see without failing the format tests.

**Rejected.**

- `jiff`: maintained, but its value with an offset holds a time zone and is not `Copy`. The
  project would have to clone implied zone rules, or write its own timestamp and offset
  type. A few more small crates cost less than that.
- Calendar arithmetic of our own: ISO weeks, leap years and offsets to maintain without a
  reason to own them.

## ADR 0006 and ADR 0007: calendar and Settings drawn by the app

**Decided.** The [calendar pop-up](design/interaction.md#elevenclock-calendar) and the
[Settings window](design/settings.md) are our own Win32, DirectWrite and Direct2D code,
shared with the clock: no UI library, performance first. Each has our own UI Automation
code. Settings keeps standard Windows edit controls for text, runs in the clock's process
and follows the Windows colors, without a theme setting of its own. A pop-up that Windows
refuses the focus stays open; one that cannot be drawn gives way to the Windows calendar.

**Why.** Prototypes on Windows showed this to be much the smallest and fastest to appear.

**Rejected.**

- `windows-reactor` (WinUI): slower, more memory, needs the Windows App Runtime.
- GPUI: slower, about 370 more packages, ignores high contrast.
- The Windows month control (`SysMonthCal32`), judged from its documentation only: no
  documented dark mode or ISO 8601 setting, other keys than ours, names in the user's
  locale.
- AccessKit: a new dependency that brings the `windows` crate.
- A mouse-only calendar, one that never activates, forcing the foreground, and a hidden
  window kept for reopening.
- Restyled dialog controls: dark mode needs most of them owner-drawn.
- Text fields of our own: accents, Asian input, selection, undo and clipboard.
- A separate Settings process: nothing heavy would justify it.
