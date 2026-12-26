# Results for issue #249

Limits were written in [`LIMITS.md`](LIMITS.md) before these numbers were collected.

This run is **not** the Windows 11 PC the issue asked for. It is a Windows Server 2022
Datacenter VM, build 10.0.20348, with a Virtual Display Driver (software/virtual
display). Windows 11 start, memory, Narrator, 150%/200% scaling and mixed-DPI checks
are still open.

## Machine and versions

| Item | Value |
| --- | --- |
| OS | Microsoft Windows Server 2022 Datacenter 10.0.20348 x64 |
| CPU | Intel Xeon Platinum 8559C, 4 logical processors |
| RAM | 16 380 MB |
| GPU / display | Virtual Display Driver |
| Rust | rustc 1.101.0 (2026-12-22) |
| Baseline Win32 | `windows-sys` 0.61.2 |
| WinUI | `windows-reactor` 0.101.0, `windows-reactor-setup` 0.101.0; crate targets Windows App Runtime 2.6.4; this machine has runtime 2.7.2 installed |
| GPUI | `gpui-kit` 1.1.0 (GPUI 0.3.0) |

Five release runs each for Win32 and GPUI. Start is process launch to the ready
file written when the page is first shown. Idle CPU and memory are sampled for
60 seconds. Spread is min–max.

## Measurements

| Measure | Win32 baseline | WinUI installed runtime | WinUI self-contained | GPUI + GPUI Kit |
| --- | --- | --- | --- | --- |
| Release exe | 216 064 B | 3 324 928 B | 3 448 320 B | 24 011 776 B |
| ZIP of what a user needs | 100 472 B | 996 204 B plus the runtime installer | 24 752 718 B | 8 459 734 B |
| Unpacked payload | 216 064 B | exe plus installed runtime | 66 311 131 B | 24 011 776 B |
| Unique crates in `cargo tree` | 10 | 20 | 21 | 372 |
| Start to usable window, median (spread) | 60.8 ms (42.3–108.3) | did not start | did not start | 92.7 ms (92.4–98.0) |
| Private working set while open, median | 1.11 MiB | — | — | 13.11 MiB |
| Private commit while open, median | 1.52 MiB | — | — | 25.30 MiB |
| Idle CPU, 60 s, median | 0% | — | — | 0% |
| After window close | process exits | — | — | process exits |
| After process exit | 0 leftover processes | error dialog until dismissed | error dialog until dismissed | 0 leftover processes |
| 20 open/close cycles, start median | 29.6 ms | — | — | 68.4 ms |
| `--keep-alive` after close | private WS 1.16 MiB, process still up | — | — | not implemented |

0.5.0 shipping baseline from the issue: 1.29 MB portable ZIP, 2.79 MB installer.

Win32 `--keep-alive` left the process running after the window closed, with private
working set essentially unchanged. That is process lifetime, not a leak across
open/close of a still-running Settings host.

## What each candidate could build

**Win32.** Date and time page with preset list, multi-line format editor, live
preview, token help, error beside an invalid format, and an editable font-family
dropdown. Light theme was used. Preview was empty until the first layout pass in
the first screenshot; a later refresh fills it. Token help needed CRLF. Curly
quotes in the error string render poorly with the default window font. Tab does
not leave the multi-line format editor.

**WinUI (`windows-reactor` 0.101.0).** The page and a custom ISO month grid
compiled. Neither the installed-runtime exe nor the self-contained exe opened a
window on this OS. Both failed with:

> The procedure entry point `TryCreatePackageDependency` could not be located in
> the dynamic link library `settings-winui.exe`.

This kernelbase exports `CreatePackageDependency` and not `TryCreatePackageDependency`.
The calendar grid was therefore not shown. Built-in `CalendarView` has no week-number
column, so the experiment used a custom grid. `ComboBox::is_editable` exists, but
0.101 still has no text binding ([windows-rs#5617](https://github.com/microsoft/windows-rs/issues/5617)); the page uses `AutoSuggestBox` for the font family. ContentDialog close
([windows-rs#5440](https://github.com/microsoft/windows-rs/issues/5440)) was not exercised because the window never opened.

**GPUI + GPUI Kit.** The same Date and time page built and ran. Invalid `%Q` shows
the Settings wording beside the editor, preview asks to fix the format, and the
preset list switches to Custom format. Font family is an editable field plus
family buttons. A custom month grid shows ISO week numbers, Monday first
(December 2026 weeks 49–53). The window is taller than a 1024×768 desktop, so the
page scrolls. Kit `ThemeMode` is Light or Dark only; high contrast is not a
separate mode. Multi-line `Textarea` consumes Tab and inserts a tab character.
The last token-help line can clip against the font-family label.

## Checks

| Check | Result on this runner |
| --- | --- |
| Keyboard, whole page | Win32: Tab works except inside the format editor. GPUI: Tab types a tab in the format editor. WinUI: not run |
| Narrator | Not listened to |
| 100% scaling | Windows used here; 150% and 200% not changed |
| Moving between displays | One virtual display |
| Close with a dialog open (#5440) | WinUI never opened |
| Licenses | Experiment lockfile is separate from `main`. Win32/WinUI stay near the app's existing Windows crates. GPUI's tree includes MPL-2.0 (`dwrote`, `option-ext`, `cbindgen`), ISC-only crates, and `windows` 0.57 / 0.61 / 0.62 beside the app's `windows-core` 0.101 |
| Installer / portable ZIP / managed launcher | Win32 stays a single small exe. GPUI is one 24 MB exe. WinUI installed-runtime needs the Windows App Runtime on the PC. Self-contained WinUI needs the exe plus ~66 MB of runtime files and locale folders |

## Verdicts

| Candidate | Settings | Calendar | Reason |
| --- | --- | --- | --- |
| Current Win32 | **use** | not in this candidate | Meets the agreed start, idle CPU and exit-memory limits, stays a small native exe, and already matches the shipping Settings controls |
| WinUI installed runtime | **look again later** | **look again later** | Built, but this Server 2022 VM cannot start it (`TryCreatePackageDependency`). Needs a Windows 11 run before a use/reject on resources. Preview API gaps remain: editable combo text, dialog-close crash |
| WinUI self-contained | **reject** for current packaging | **reject** for current packaging | Same start failure here, and the unpacked payload is 66 MB against a 2.79 MB installer |
| GPUI + GPUI Kit | **look again later** | **reject** for one small grid | The page and ISO week grid can be built, and start is under 1 s, but the exe is 24 MB, private working set is about 12× Win32, the crate count is 372, licenses leave the current allowlist, and high contrast / Tab order are unfinished |

No candidate beat the Win32 baseline on this evidence, so this experiment does
not open a Settings redesign plan. #240's "too heavy for one small grid" argument
is supported for GPUI by the process cost of hosting that grid; WinUI's calendar
cost is still unmeasured on Windows 11.

## Still to run on Windows 11

- WinUI installed-runtime and self-contained start, memory, idle CPU, and close
- First start after reboot
- Narrator
- 150% and 200% scaling, and moving between displays
- High contrast for Win32 and GPUI
- A PC with a DisplayLink dock, if that is distinct from this virtual display
