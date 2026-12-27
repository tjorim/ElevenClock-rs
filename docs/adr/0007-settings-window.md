# ADR 0007: the Settings window is drawn by the app

Date: 2026-12-27. Status: **Accepted**. Decision for
[#254](https://github.com/tjorim/ElevenClock-rs/issues/254). The app keeps its
dialog-based window until every page exists in the new one.

| Decision | |
| --- | --- |
| Drawing | Our own Win32, DirectWrite and Direct2D code, shared with the clock and the calendar. No UI library, no new dependencies, performance first |
| Text fields | Standard Windows edit controls inside a drawn frame |
| Screen reader | Our own UI Automation code for what is drawn; the edit controls bring their own |
| Process | The clock's own |
| Colors | The Windows mode for apps, the accent color and high contrast. No theme setting |

## Context

The dialog-based window looks dated. [#249](https://github.com/tjorim/ElevenClock-rs/issues/249)
built one Settings page three ways and CI ran them on Windows 11 ARM64 and Server 2025
x64. Pairs below are ARM64 / x64, medians on shared virtual machines, so they only compare
the versions with each other.

| Settings page | Window visible | Private working set, open |
| --- | --- | --- |
| Win32 | 51 / 35 ms | 1.4 / 1.3 MiB |
| `windows-reactor` 0.101.0, installed runtime | 160 / 155 ms | 21.4 / 22.5 MiB |
| GPUI Kit 1.1.0 | 127 / 120 ms | 12.7 / 13.0 MiB |

The Win32 page was a small one with standard controls, not the window described here.
The new window is measured against the current one by
`scripts/test-rust-settings-window.ps1`.

## Rejected

* **`windows-reactor` (WinUI)**: slowest and heaviest, and needs the Windows App Runtime
  or a 24.8 MB download.
* **GPUI**: about 370 more packages, and it ignores high contrast.
* **Restyling the standard controls**: the dialog's controls cannot follow dark mode and
  the Windows 11 look without owner-drawing most of them.
* **Text fields of our own**: accents, Asian input, selection, undo and the clipboard are
  a lot to rebuild.
* **A separate Settings process**: nothing heavy is loaded that would justify it.

## Consequences

* We build and maintain layout, keyboard handling and screen-reader support.
* Layout, focus order, hit testing and the drawing commands are tested on any host; the
  window itself needs Windows tests.
