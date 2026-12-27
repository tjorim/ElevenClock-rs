# Settings UI experiment (issue #249)

This workspace is **not** part of the shipping app. It has its own lock file so
`main`'s dependencies, license inventory and release checks stay untouched.
Nothing here is packaged.

The Date and time page is rebuilt four ways as a separate process that never
reads or writes real preferences:

| Binary | Candidate |
| --- | --- |
| `settings-win32` | Current Win32 controls (baseline) |
| `settings-winui` | `windows-reactor` 0.101.0, installed Windows App Runtime |
| `settings-winui-sc` | Same page, self-contained runtime staged beside the exe |
| `settings-gpui` | `gpui-kit` 1.1.0 |

WinUI and GPUI also draw a month grid with ISO week numbers inside the page. Limits used to
judge the numbers are in [`LIMITS.md`](LIMITS.md). The recorded run is in
[`RESULTS.md`](RESULTS.md).

## Build

From this directory, with the MSVC toolchain:

```powershell
cargo build --release --locked
```

Flags. `--keep-alive` and `--cycles` work in `settings-win32` only, `--ready-file` in
`settings-win32` and `settings-gpui`, and `high-contrast` has no palette of its own:

```text
--theme system|light|dark|high-contrast
--calendar
--dialog          (WinUI and GPUI) open the test dialog at start
--no-title-bar    (WinUI) leave out the custom title bar
--ready-file PATH
--keep-alive
--cycles N
```

## Measure

```powershell
./scripts/measure.ps1
```

The sampler accepts an arbitrary process name, reports private working set and
private commit, and times launch to the first visible window. It measures Win32 and
GPUI by default; pass `-Only settings-winui,settings-winui-sc` on Windows 11.

## Automated checks

`.github/workflows/settings-ui-experiment.yml` builds the candidates on GitHub's
Windows 11 (ARM64) and Windows Server 2025 (x64) machines, installs the Windows App
Runtime and runs `scripts/test-candidates.ps1`: start, screenshots per theme, control
names, Tab order, typing, and closing with a dialog open. Results are in the run
summary and its artifacts. Those machines are shared and virtual, so their timings
only compare the candidates roughly.
