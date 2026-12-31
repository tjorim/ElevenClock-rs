# Developer documentation

For people who change ElevenClock-rs. These pages are read on GitHub; the website does not
publish them.

Start with the [contributor guide](contributing.md): the workspace, the commands, CI and the
contracts to keep.

## Other applications in the workspace

[Blurt](../crates/blurt/README.md) runs the command bar and notes on their own.
[SlickClock](../crates/slickclock/README.md) combines them with the clock and calendar.
Each has its own Windows build and smoke test. The default build and the installer
remain specific to ElevenClock-rs.

## Design

How each part works: the rules, the limits and what is surprising about Windows. What the
code and tests already say is not repeated.

| Topic | File |
| --- | --- |
| Clock state, scheduling and effects (pure core) | [`state-and-scheduling.md`](design/state-and-scheduling.md) |
| Format strings in the code | [`format.md`](design/format.md) |
| Saved preferences: encoding, validation, recovery | [`preferences.md`](design/preferences.md) |
| Finding the taskbar clock and the discovery helper | [`discovery.md`](design/discovery.md) |
| DirectWrite rendering, DPI, theme, overflow | [`rendering.md`](design/rendering.md) |
| Runtime, monitors, Explorer recovery, shutdown | [`lifecycle.md`](design/lifecycle.md) |
| Clock actions, tooltip, calendar, tray, keyboard and accessibility | [`interaction.md`](design/interaction.md) |
| Settings window and the preference flow | [`settings.md`](design/settings.md) |
| Visual format editor, shared templates and local presets | [`templates.md`](design/templates.md) |
| Support status, Copy diagnostics, local logs | [`diagnostics.md`](design/diagnostics.md) |
| Opt-in login startup and the uninstall contract | [`startup.md`](design/startup.md) |
| Update checks | [`update-check.md`](design/update-check.md) |
| Managed launcher | [`managed-launcher.md`](design/managed-launcher.md) |

Screenshots used by a page live in [`design/images/`](design/images). The format language
itself is in [`FORMAT.md`](../crates/clock-core/FORMAT.md).

## Decisions

[Decisions](decisions.md): what was chosen over what, and why.

## Project

| Page | What it is |
| --- | --- |
| [Releasing](releasing.md) | Native x64 packaging, installer ownership and publishing a release |
| [Dependencies](dependencies.md), [dependency notices](dependency-notices/README.md) | Dependency policy and bundled third-party notices |
| [Licensing](licensing.md) | The Apache 2.0 decision and artwork provenance |
| [Product name](product-name.md) | The name, listing copy and distribution channels |
| [Website development](../site/README.md) | Building, checking and publishing the website |
| [Code of conduct](../CODE_OF_CONDUCT.md) | What is expected of everyone taking part |

Docs describe the app as it is now, except the [changelog](../CHANGELOG.md)
and [roadmap](../PLAN.md). Verification logs,
screenshots and dated run records from development are in Git history
([migration guide](migration.md#legacy-reference)).
