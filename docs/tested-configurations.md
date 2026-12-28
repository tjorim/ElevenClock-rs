# Tested configurations and known limitations

What ElevenClock-rs has actually been run on, and what has not been checked. Raw
screenshots, logs and measurements from development are in Git history, not in the tree.

## Reference machine

Windows 11 Home 10.0.26300.9711 (26H2) x64 in a virtual machine, one 1536×1106 display at
125%, release build (`x86_64-pc-windows-msvc`). Earlier development runs also used
Windows 11 10.0.26200 and two 1280×720 displays at 100%. The maintainer additionally used
the app for a full workday on a physical laptop and handled the multi-display, mixed-DPI
and Explorer-recovery checks on their own hardware.

## Checked

| Area | Result |
| --- | --- |
| Settings | Opens from the taskbar and Start; presets, preview, Apply, Cancel, Reset and Exit; invalid stored preferences recovered (7/7); overflow rejected in Settings; 20/20 repeated launch/Settings cycles with flat handle/GDI/USER counts |
| Clock replacement | Primary taskbar on 26300.9711; split secondary clock located and replaced, with and without a UIA-visible bell (the three-monitor laptop's secondary bar exposes none); three displays overlaid with All displays |
| Taskbar states | Auto-hide reveal 3/3; full-screen window hide/restore; tray re-layout (do-not-disturb bell) followed within 5 s |
| Neighbours | Native calendar opens on click; bell and Show Desktop clicks unaffected |
| Session and time | Lock/unlock; time-zone changes and clock jumps (the clock matched local time to the second afterwards) |
| Recovery | Explorer restart ×3 with the same process and flat handles; a forced kill of the app reveals the native clock; quiet `--startup` launch |
| Startup and install | Per-user install, Start menu launch, startup on/off/repair without UAC on a standard account; update, uninstall and rollback between two development builds |
| Managed ZIP | On the hosted Windows runner (disposable account): the real launcher deploys from a temporary source folder; the app reports `Managed: yes`; Startup registers the local launcher; a changed source replaces the local copy on the next launch; setup refuses while the managed copy is present; `--uninstall` removes it |
| Managed inventory | Local Windows x64 validation: supervised local launcher reporting with an already-running app and invalid/missing central app payload; stable installation ID; configuration revocation; configuration reads and report replacement over loopback SMB (`\\localhost\C$`); administrator summary command and failure-preserves-output behavior. Native launch-to-report validation used a process-local scratch HKCU view to isolate the existing installer registration. On Windows Server 2022 (workgroup, this check): `LookupAccountSid` for the local account, 20 samples, median 0.25 ms (one 22 ms sample); `--inventory-summary --skip-owner-check` of 300 reports in 1.5 s from a local folder and 4.0 s through `\\localhost\C$`; two throwaway local accounts over a loopback SMB drop box, each able to create and rewrite its own file and unable to list, read, overwrite, delete or rename the other's |
| What's new after an update | Portable tests: the announced and notified versions, new installation, update from 0.5.0, patch update, downgrade, unusable preferences, the menu, the click target of the last notification and the moment of the notification. A script on the hosted Windows runner drives a debug build with something to announce: banner on every page, both buttons, the menu item, a simulated notification click, a quiet restart, a managed copy, both machine policies, and the banner at 100/125/150/200% and in high contrast. It does not see the notification itself, Do Not Disturb, a locked session or a real silent update |
| Support | Status, Refresh and Copy diagnostics; the report contains no user name or path |
| Templates | Local Windows x64: first/second-instance imports, draft preservation, Apply/Cancel, local preset save/load/delete, clipboard sharing, native dialog tab order and accessible button names; per-user `elevenclock:` enable/disable and real Shell dispatch including Unicode, ampersands and percent literals. The foreground keyboard-injection harness could not activate the dialog on this local desktop; direct native control/dispatch checks ran separately. The hosted Windows scripts check taking over an entry whose program is gone, refusing one whose program exists, and the managed launcher's one-time registration |
| Accessibility | UIA name, role and Invoke on the clock; keyboard access to Settings and the tray menu; Settings layout at 100/125/150/200% and in high contrast (CI) |

## Resource use

Ten minutes per format on the reference machine (8 logical processors), release build:

| Format | CPU (% of machine) | Private working set |
| --- | --- | --- |
| Date only (`%g%V.%u`) | 0.0116% | 3.01 MiB |
| Minutes (`%H:%M`) | 0.0110% | 3.39 MiB |
| Seconds (`%H:%M:%S`) | 0.0080% | 2.71 MiB |

No growth within any run. To measure again, choose the format in Settings with one app
instance running, then:

```powershell
./scripts/measure-rust-resources.ps1 -DurationSeconds 600 -IntervalSeconds 10 -Label minutes -Workload '%H:%M'
```

The script cannot see timer-wake or discovery rates.

## Not checked, or known limitations

- **Taskbar on the top or side of the screen.** The placement rules are covered by
  portable tests only. It has not been run on Windows, so it is unknown whether
  discovery can confirm the clock on a side taskbar; if it cannot, the Windows clock is
  left alone.
- **Clocks away from the Windows clock's place.** A second clock, a clock at the top or
  bottom of the screen or moved by a vertical offset, and a clock pinned to the desktop
  have not been checked on Windows. This includes what pinned clocks do after
  **Show desktop** (`Win+D`).
- **Other Windows builds.** Only 26300.9711 (and 26200 during development) were run.
  Other stock Windows 11 x64 builds are assumed to work. If discovery cannot confirm
  the clock, the native clock is left alone.
- **Narrator speech.** The UIA data and events it relies on are verified; nobody has
  listened to it.
- **ElevenClock calendar.** CI drives the pop-up window with keys, clicks and a UI
  Automation client on hosted runners, started without the clock. The lifecycle check
  also chooses it in Settings, then opens it from the real clock with a mouse click and
  with UI Automation Invoke. The pop-up check copies the selected day with clicks, keys
  and UI Automation Invoke and reads the clipboard back, also while the script holds the
  clipboard. It also draws each built-in theme, a theme file and a broken one, and the
  Settings check chooses themes and opens the themes folder. The pop-up check also opens
  each spacing with the Today button and selected day hidden or shown, and without week
  numbers, clicks in compact and large spacing and without week numbers, uses keys
  in large and T and Ctrl+C without their buttons, reads the UI Automation children,
  applies another layout to an open pop-up (also hiding the week numbers) and checks that comfortable is used where
  large does not fit beside an anchor; the Settings check saves and reopens the layout
  choices. It opens months side by side and both tall views in each spacing and each once
  with every part hidden, expecting one month where the runner's work area has no room,
  and checks that one month is shown beside an anchor that leaves no room on any display.
  Where a view fits, it reads its grids and uses clicks across months, keys side by side
  and buttons and the wheel in the tall views. It turns the wheel over one month, in whole
  notches and in small parts. The time to open each view is recorded. A second job opens each view at
  150% and 200% display scaling, and with the real release app opens the calendar from
  the clock at those scales, in Windows high contrast (checking its system colors), with
  an auto-hide taskbar and again after an Explorer restart closed it; it records the time
  from a click on the clock to the drawn calendar. It does not check a precision
  touchpad, views other than one month in high contrast or how the month names look, theme
  fonts wider than the usual one, or a changed file at a second opening. It does not check that the copy announcement reaches a client, how cut-off
  text looks, or pasting into other programs. Not tested: Narrator, high contrast on a
  real screen, several displays and a real Windows 11 PC.
- **Managed ZIP.** The launcher flow (deploy, managed mode, launcher startup entry,
  update on the next launch, installer refusal, uninstall) runs on the hosted Windows
  runner only. Inventory configuration/publication and summary reads were checked over
  loopback SMB; this does not verify another server or per-user share/NTFS isolation.
  Not tried: a remote file share, domain-account resolution (including `LookupAccountSid`
  with no domain controller reachable), the Local intranet zone setup, a VPN or
  offline start, AppLocker or Software Restriction Policies, or Group Policy or Intune
  deployment. Non-persistent and roaming profiles are also untried (the startup entry
  roams, the files do not). The [managed deployment guide](managed-deployment.md) and
  [inventory and reports](inventory.md) say where they rely on this.
- **Actual sign-out/sign-in startup** and a clean first-run machine without developer
  runtimes.
- **Secondary taskbars** have no `TrayNotifyWnd`, so a tray re-layout there waits for the
  next discovery.
- **Tests disturb a live desktop.** `cargo test --workspace --locked` opens UI Automation fixture
  windows that take focus. Do not run it during interactive checks.
- **External minimize.** A tool that minimizes the overlay from another process (some
  screen-control tools do) used to latch an overflow; the overlay now restores itself, but
  only this one tool was tried.
- **Overlay memory on a software-rendering dock.** On the docked work machine (DisplayLink,
  Windows 11 26200) private commit steps up once, by ~52 MB, when the second overlay window
  and its Direct2D surface are created; each further overlay costs ~1 MB private and a few MB
  resident. The ~26 MB Task Manager shows is the resident view, not the commit charge, and
  Windows trims most of the step again. Not investigated on a GPU path.
- **`K32GetProcessMemoryInfo` rejects its documented sizes there.** Both the plain and the
  EX counter sizes were refused with `ERROR_INSUFFICIENT_BUFFER` (122) on 26200; a
  512-byte buffer is accepted. A probe that trusts the documented struct sizes reads nothing.
- **Resource sampler soak on the docked three-monitor machine.** 57 samples over ~10 minutes
  on the home dock with three overlays: private working set 26.28-26.97 MiB, under the
  script's 40 MiB target; slope +2.3 MiB/h, a slight climb that a ten-minute soak cannot
  separate from heap settling or sampling noise. Handles (669->655) and threads (41->36)
  fall as the process settles; GDI objects, user objects and top-level windows are flat.
  CPU 0.008% of machine against the 0.2% target. A longer soak would separate the climb.
  Machine: HP ZBook Fury G1i, Windows 11 Enterprise 25H2 build 26200 (UBR 9974), three
  1920x1200 panels at 96 DPI - the same OS build as the work machine, so the counter
  quirk above is a build property, not a machine one.
