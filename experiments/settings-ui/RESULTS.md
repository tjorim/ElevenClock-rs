# Results for issue #249

**Partial.** This ran on a Windows Server 2022 VM, not the Windows 11 PC the issue
asks for. WinUI could not start there, so it has no runtime numbers. The limits in
[`LIMITS.md`](LIMITS.md) were written before measuring, but the agent chose them
from the issue's suggestions; the maintainer has not agreed to them.

## Machine and versions

| Item | Value |
| --- | --- |
| OS | Windows Server 2022 Datacenter 10.0.20348 x64 |
| CPU, RAM | Intel Xeon Platinum 8559C, 4 logical processors, 16 GB |
| Display | One virtual display, 1024×768, Virtual Display Driver |
| Rust | 1.101.0 |
| Win32 | `windows-sys` 0.61.2 |
| WinUI | `windows-reactor` and `windows-reactor-setup` 0.101.0, targeting runtime 2.6.4. The runtime was **not** installed: winget only downloaded the 2.7.2 installer (125 MB) |
| GPUI | `gpui-kit` 1.1.0 |

## Measurements

Five release runs each; median (min–max). The Win32 page is a small copy of the
Date and time page made for this experiment, not the shipping Settings window.

| Measure | Win32 copy | WinUI, installed runtime | WinUI, self-contained | GPUI Kit |
| --- | --- | --- | --- | --- |
| ZIP | 0.10 MB | 1.00 MB plus the runtime | 24.8 MB | 8.5 MB |
| Unpacked | 0.22 MB | 3.3 MB plus the runtime | 66 MB | 24 MB |
| Packages in the Windows build | 10 | 20 | 20 | 373 |
| Launch to first visible window | 29 ms (27–54) | did not start | did not start | 62 ms (61–69) |
| Private working set, open for 60 s | 1.06 MiB (1.05–1.07) | — | — | 13.1 MiB (12.2–13.3) |
| Private commit, open for 60 s | 1.52 MiB (1.50–1.53) | — | — | 25.3 MiB (23.6–25.7) |
| CPU, open and idle for 60 s | 0% | — | — | 0% |
| Processes left after closing | 0 | — | — | 0 |

- 0.5.0 for comparison: 1.29 MB portable ZIP, 2.79 MB installer.
- A visible window may not have painted yet, so the launch times are a lower bound
  for "usable". They were taken in a separate set of runs from the memory figures.
- Win32, one process, 21 windows opened and closed: private working set went from
  1.20 to 1.36 MiB and commit from 1.69 to 1.88 MiB. GPUI and WinUI do not
  implement `--cycles` or `--keep-alive`, so memory after closing is unknown for them.

## What was built

**Win32.** Preset list, format editor, preview, token help, error text and an
editable font dropdown. The screenshots predate later fixes to the empty first
preview and the token line breaks; those fixes were not checked on screen. When
tested, Tab did not leave the format editor; a later attempt to fix it is untested.

**WinUI.** The page compiles, but neither exe starts on this OS: it does not export
`TryCreatePackageDependency`, which both import. Nothing about its look or behaviour
was seen. `ComboBox` has no text binding
([windows-rs#5617](https://github.com/microsoft/windows-rs/issues/5617)), so the
page uses `AutoSuggestBox` for the font.

**GPUI.** The page works, including the error text. Gaps: the font picker is a text
field with a row of buttons, not a dropdown; Tab types a tab character in the format
editor; the last token line is clipped; `--theme high-contrast` just shows light.

**Calendar.** Both month grids are drawn inside the Settings page. The borderless
pop-up the issue asks for was **not built**, so its cost was not measured. The GPUI
grid shows correct ISO weeks for December 2026. The WinUI grid was never seen.

## Licenses

GPUI's Windows build includes terms outside the app's license allowlist: MPL-2.0
(`option-ext`), CC0-1.0 (`notify`), BSL-1.0 (`xxhash-rust`), 0BSD (`enum-iterator`),
Zlib (`foldhash`, `slotmap`) and BSD-2-Clause (`arrayref`). It also adds `windows`
and `windows-core` 0.62. The license checker and the advisory audit were not run.

## Verdicts against the limits

| Candidate | Settings | Calendar | Reason |
| --- | --- | --- | --- |
| Win32 | keep for now | — | Nothing measured here justifies replacing it |
| WinUI, installed runtime | undecided | undecided | Never ran |
| WinUI, self-contained | reject, on size | reject, on size | 24.8 MB download against the 2.79 MB limit |
| GPUI Kit | reject, on size | reject, on size | 8.5 MB download against the 2.79 MB limit. Its start time and idle CPU were fine |

Both rejections rest on the download limit alone. If the maintainer allows a larger
download, GPUI is open again and self-contained WinUI needs a Windows 11 run.

For #240 this shows only that GPUI adds about 8.5 MB and 370 packages, and that a
Settings page in it holds about 13 MiB. It is not a measurement of a calendar pop-up.

## Not done

- Everything on Windows 11, including all WinUI runtime numbers
- First start after a reboot
- Clean build time per candidate (one build of all of them took 6 min 9 s)
- The borderless calendar pop-up
- Dark and high contrast, in any candidate
- Narrator, 150% and 200% scaling, moving between displays, a DisplayLink dock
- Closing with a dialog open
  ([windows-rs#5440](https://github.com/microsoft/windows-rs/issues/5440)); no
  candidate has a dialog
- Trying the files in the installer, portable ZIP or managed launcher
