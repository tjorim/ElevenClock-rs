# Developer documentation

For people who change ElevenClock-rs. These pages are read on GitHub; the website does not
publish them.

Start with the [contributor guide](contributing.md): the workspace, the commands, CI and the
contracts to keep.

## Design

Why each part behaves as it does: the reasons, the limits and what is surprising about
Windows. What the code and tests already say is not repeated.

| Topic | File |
| --- | --- |
| Clock state, scheduling and effects (pure core) | [`state-and-scheduling.md`](design/state-and-scheduling.md) |
| Format strings in the code | [`format.md`](design/format.md) |
| Finding the taskbar clock and the helper process | [`discovery.md`](design/discovery.md) |
| Update checks: request, worker and scheduling | [`update-check.md`](design/update-check.md) |
| The managed launcher and switching to the installer | [`managed-launcher.md`](design/managed-launcher.md) |
| Saved preferences: encoding, validation, recovery | [`preferences.md`](design/preferences.md) |
| DirectWrite rendering, DPI, theme, overflow | [`rendering.md`](design/rendering.md) |
| Runtime, monitors, Explorer recovery, shutdown | [`lifecycle.md`](design/lifecycle.md) |
| Clock actions, tray, keyboard and accessibility | [`interaction.md`](design/interaction.md) |
| Settings window and the preference flow | [`settings.md`](design/settings.md) |
| Visual format editor, shared templates and local presets | [`templates.md`](design/templates.md) |
| Support status, Copy diagnostics, local logs | [`diagnostics.md`](design/diagnostics.md) |
| Opt-in login startup and the uninstall contract | [`startup.md`](design/startup.md) |

Screenshots used by a page live in [`design/images/`](design/images). The format language
itself is in [`FORMAT.md`](../crates/clock-core/FORMAT.md).

## Decisions

[`decisions.md`](decisions.md) has a short entry for each choice that was weighed and
settled, numbered ADR 0001 onwards: what was decided, why, and what was rejected. When to
add one is in the [contributor guide](contributing.md#website-and-documentation).

## Project

| Page | What it is |
| --- | --- |
| [Releasing](releasing.md) | Native x64 packaging, installer ownership and publishing a release |
| [Dependencies](dependencies.md), [dependency notices](dependency-notices/README.md) | Dependency policy and bundled third-party notices |
| [Licensing](licensing.md) | The Apache 2.0 decision and artwork provenance |
| [Product name](product-name.md) | The name, listing copy and distribution channels |
| [Website development](../site/README.md) | Building, checking and publishing the website |
| [Code of conduct](../CODE_OF_CONDUCT.md) | What is expected of everyone taking part |

Docs describe the app as it is now, except [`whats-new.md`](whats-new.md). Verification logs,
screenshots and dated run records from development are in Git history
([migration guide](migration.md#legacy-reference)).
