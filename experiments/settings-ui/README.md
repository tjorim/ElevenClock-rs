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

WinUI and GPUI also open a month grid with ISO week numbers. Limits used to
judge the numbers are in [`LIMITS.md`](LIMITS.md). The recorded run is in
[`RESULTS.md`](RESULTS.md).

## Build

From this directory, with the MSVC toolchain:

```powershell
cargo build --release --locked
```

Useful flags (every binary):

```text
--theme system|light|dark|high-contrast
--calendar
--ready-file PATH
--keep-alive
--cycles N
```

## Measure

```powershell
./scripts/measure.ps1
```

The sampler accepts an arbitrary process name, reports private working set and
private commit, and records start-to-ready time. See issue #249 for the full
checklist.
