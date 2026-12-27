# Opt-in login startup

## The owned registry value

The app owns the value **`ElevenClockRust`** in
`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`:
`"<path to elevenclock-rs.exe>" --startup`. It also reads Windows' own on/off flag for it
under `...\Explorer\StartupApproved\Run`, and deletes that flag when the user turns startup
on or off in the app. Nothing else is touched: no HKLM, service, scheduled task or UAC.

The legacy ElevenClock writes `elevenClock` to the same key. Registry value names are
case-insensitive, so ours differs by more than case. `--startup` starts the clock quietly
and does nothing when an instance already runs.

Startup is never turned on for the user, and a stale or moved entry is never rewritten
silently: launching the app and opening the page leave it alone, and only **Repair** points
it at this executable (turning the switch off removes it). Installed and portable copies share the value name on purpose: only one of them can
start at sign-in, and the page says which.

## Managed mode: the launcher is the registered program

When `elevenclock-rs-launcher.exe` sits in the app's own folder, the copy is managed
([ADR 0004](../adr/0004-managed-launcher.md)) and the registered program is the launcher,
so each sign-in picks up updates. Only that fixed name in that folder counts, never a path
from configuration, the environment or the registry.

An entry that already points at the app stays valid when the launcher is added. Until the
user turns Startup off and on again, sign-in starts the app directly and skips the
launcher's update step.

## On the General page

![Startup page](images/startup/startup-page.png)

(The picture is of an earlier window and awaits a new capture.) The **Start with Windows**
switch is the registration itself, not a draft: it acts immediately, and Apply,
Cancel and Reset to defaults do not touch it. The page is rewritten from the registry after
every action and each time it is opened, because Task Manager and Windows Settings can
change the registration. An unreadable registry is never shown as "off".

## Installer cooperation and uninstall contract

The installer registers nothing. Which values uninstall may remove is in
[identity and ownership](../releasing.md#identity-and-ownership).

## Known limits

- The page does not watch the registry: a change made while it is on screen appears after
  the next action or opening.
- A registration on a UNC or removable path is reported as moved while that location is
  unreachable, although it may work later.
- Group Policy or an administrator can remove or block Run entries; the app cannot override
  such a policy.
