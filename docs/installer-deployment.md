# Installer deployment guide

For IT teams that package the normal ElevenClock-rs installer (`…-x64-setup.exe`) with
Intune, Configuration Manager or a similar tool.

## Summary

| Question | Answer |
| --- | --- |
| Package | `ElevenClock-rs-<version>-x64-setup.exe` from the [releases page](https://github.com/tjorim/ElevenClock-rs/releases), an [Inno Setup](https://jrsoftware.org/isinfo.php) installer |
| Target | Stock Windows 11 (build 22000 or later) on x64. Setup refuses Windows 10 and ARM64 |
| Context | The signed-in user, not elevated. Never SYSTEM or another administrator account |
| Install and upgrade | `ElevenClock-rs-<version>-x64-setup.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPP` |
| Uninstall | `"%LOCALAPPDATA%\Programs\ElevenClock-rs\unins000.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPP` |
| Detection | The uninstall entry in `HKCU` together with the file version of `elevenclock-rs.exe` ([details](#detection)) |
| Exit codes | `0` is success. `1` and `7` mean that setup refused, `20` that `/REPLACEOTHER` did not finish. Any other non-zero value is a failure too ([details](#exit-codes-and-logs)) |
| Restart | Setup never needs a Windows restart |
| After the install | The user opens the app from Start once, and turns on startup if they want it |
| Trust | The files are not code-signed ([details](#trust-and-applocker)) |

No deployment tool has been tried with this installer yet. Read [what has not been
tested](#what-has-not-been-tested) and run a pilot first.

`/CLOSEAPP`, `/REPLACEOTHER` and the update-check policy need 0.5.0 or later.
Older versions ignore them.

## Choose a package

This guide is for the installer. [Choosing a package](choosing-a-package.md) compares it
with the managed and portable ZIPs.

Use one kind per Windows account. The installer and the managed launcher both use
`%LOCALAPPDATA%\Programs\ElevenClock-rs`, so each refuses to work while the other's copy is
there. To move an account to the installer, see
[Switch from a managed or portable copy](#switch-from-a-managed-or-portable-copy).

## Run it as the signed-in user

The installer is per user. It writes only to the profile and registry of the account that
runs it, and there is no all-users option.

- **Not as SYSTEM or another account.** The install would succeed, but in the profile of
  that account. The signed-in user would get nothing.
- **Not elevated.** An installer without elevation cannot close an app that runs elevated,
  and an elevated installer starts the clock again as an elevated app.
- **Once per user.** On a shared PC, every user needs their own install, upgrade and
  uninstall.

| Tool | Setting |
| --- | --- |
| Intune (Win32 app) | *Install behavior*: **User**. For users who are administrators of the PC, Intune [runs the installation with administrator rights by default](https://learn.microsoft.com/en-us/intune/app-management/deployment/add-win32), so the points about elevation above apply to them |
| Configuration Manager | *Installation behavior*: [**Install for user**](https://learn.microsoft.com/en-us/intune/configmgr/apps/deploy-use/create-applications). The logon requirement is then always *Only when a user is logged on* |

## Install and upgrade

The same command installs and upgrades. Do not uninstall the old version first.

```bat
ElevenClock-rs-<version>-x64-setup.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPP /LOG="%TEMP%\ElevenClock-rs-setup.log"
```

| Option | Effect |
| --- | --- |
| `/VERYSILENT` | Shows no wizard and no progress window |
| `/SUPPRESSMSGBOXES` | Shows no messages. Setup takes the safe answer and reports failures through the exit code |
| `/NORESTART` | Never restarts Windows |
| `/CLOSEAPP` | Lets a silent setup close a running clock. Without it, setup refuses while the clock runs |
| `/REPLACEOTHER` | Takes over from a managed or portable copy. Add it only [for that purpose](#switch-from-a-managed-or-portable-copy) |
| `/LOG="<file>"` | Writes a log. The user must be able to write to that path: setup stops if it cannot create the file |

`/CLOSEAPP` and `/REPLACEOTHER` belong to this installer. The others are
[standard Inno Setup options](https://jrsoftware.org/ishelp/topic_setupcmdline.htm). The
standard `/CLOSEAPPLICATIONS` is a different option and does not replace `/CLOSEAPP`.

`%TEMP%` in the command is expanded by the shell or the deployment tool. If your tool does
not expand variables, use plain `/LOG`, which creates a uniquely named log in the user's
`TEMP` folder. Do not change the folder with `/DIR`: this guide and the managed launcher
rely on the default one.

### When the clock is running

With `/CLOSEAPP`, setup asks the clock to exit, waits up to about 30 seconds, replaces the
files and starts the clock again without opening Settings. Changes in the Settings window
that the user has not applied are lost. Setup never terminates the app by force: if the
clock does not exit in time, setup stops with code 7 and changes no files. A clock that
was not running is not started.

A running portable copy is closed too, and that same copy is started again unless you use
`/REPLACEOTHER`, which starts the installed copy instead.

If you wrap the command in PowerShell, do not use `Start-Process -Wait`. It also waits for
the clock that setup starts. Wait for the setup process only:

```powershell
$log = Join-Path $env:TEMP 'ElevenClock-rs-setup.log'
$setup = Start-Process -FilePath '.\ElevenClock-rs-<version>-x64-setup.exe' -PassThru -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/CLOSEAPP', "/LOG=`"$log`""
$null = $setup.Handle   # Keeps the exit code available.
$setup.WaitForExit()
exit $setup.ExitCode
```

## Uninstall

```bat
"%LOCALAPPDATA%\Programs\ElevenClock-rs\unins000.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPP /LOG="%TEMP%\ElevenClock-rs-uninstall.log"
```

Run it as the same user. With `/CLOSEAPP`, it closes a running clock first and does not
start it again. Without it, it refuses while the clock runs.

- If your tool does not expand `%LOCALAPPDATA%`, use a script that reads the program path
  from the `UninstallString` value of the [uninstall entry](#detection).
- Wait for one uninstall to finish completely before you install again. The uninstaller
  deletes itself a moment after it returns. A setup that starts before that names its own
  uninstaller `unins001.exe`, and the command above no longer finds it. The
  `UninstallString` value is always right.
- Do not use the `QuietUninstallString` value as it is. Inno Setup writes it without
  `/CLOSEAPP`.
- The uninstaller of 0.4.0 and older does not know `/CLOSEAPP`. Upgrade first, or let the
  user exit the clock.

## Detection

Check both of these in the context of the signed-in user:

| What | Where |
| --- | --- |
| Uninstall entry | `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\{97911B67-52D7-4D9B-B833-29303BC540A7}_is1`, value `DisplayVersion` (text, for example `0.4.0`) |
| App | `%LOCALAPPDATA%\Programs\ElevenClock-rs\elevenclock-rs.exe`, file version (for example `0.4.0.0`) |

- **The file alone is not enough.** A managed copy has the same path and version. Only the
  installer creates the uninstall entry.
- **Compare with "greater than or equal to"** if users may install newer versions
  themselves. Compare as a version, not as text.
- **Check the context.** If your tool evaluates a rule as SYSTEM, `HKCU` and
  `%LOCALAPPDATA%` point to the SYSTEM profile and the app is never found. Confirm this in
  your pilot.
- **32-bit or 64-bit does not matter.** This part of `HKCU` is
  [shared by both](https://learn.microsoft.com/en-us/windows/win32/winprog64/shared-registry-keys).

This script prints a line only when the wanted version is installed and no managed
launcher is left. Intune and Configuration Manager both read output with exit code 0 as
"installed". The script has not been tried in either tool.

```powershell
$wanted = [version]'<version>'   # Three parts, for example 0.4.0
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{97911B67-52D7-4D9B-B833-29303BC540A7}_is1'
$folder = Join-Path $env:LOCALAPPDATA 'Programs\ElevenClock-rs'
$exe = Join-Path $folder 'elevenclock-rs.exe'
$launcher = Join-Path $folder 'elevenclock-rs-launcher.exe'
if ((Test-Path -LiteralPath $key) -and (Test-Path -LiteralPath $exe) -and !(Test-Path -LiteralPath $launcher)) {
    $found = [version](Get-Item -LiteralPath $exe).VersionInfo.FileVersion
    if ($found -ge $wanted) { Write-Output "ElevenClock-rs $found" }
}
exit 0
```

Detection shows what is installed, not what runs. A user can still run a portable copy
beside the installed one.

## Exit codes and logs

| Setup code | Meaning | What to do |
| --- | --- | --- |
| 0 | Installed | |
| 1 | Setup refused at the start: a managed copy is present, or the clock runs and `/CLOSEAPP` is missing | Fix the command. Trying again does not help |
| 7 | Setup refused before it changed files: the clock or a managed launcher did not exit in time, the clock could not be closed, or `/REPLACEOTHER` was combined with another `/DIR` | Try again later, without `/DIR` |
| 20 | Only with `/REPLACEOTHER`: the app is installed, but the other copy was not replaced completely | Run the same command again |
| Other | See [Setup exit codes](https://jrsoftware.org/ishelp/topic_setupexitcodes.htm) | Read the log |

Do not register 1, 7 or 20 as success codes. The uninstaller returns 0 when it is done and
[any other value](https://jrsoftware.org/ishelp/topic_uninstexitcodes.htm) when it refused
or failed.

Codes 1 and 7 can have more than one cause. These log lines tell them apart:

| Log line starts with | Cause |
| --- | --- |
| `refused: managed copy present` | A managed copy is installed for this user (code 1, or code 7 with `/DIR`) |
| `refused: managed copy is running` | A managed copy runs from another folder (code 7) |
| `refused: app still running; exit ElevenClock-rs first, or use /CLOSEAPP` | `/CLOSEAPP` is missing (code 1) |
| `refused: app still running, and` | The clock cannot be closed. It may run elevated (code 7) |
| `timed out:` | The clock, its helper process, a managed launcher or another session of this user still uses the program files (code 7) |
| `closing:`, `closed:` | The clock was asked to exit, and has exited |
| `restarted:`, `restart skipped:`, `restart failed:` | What happened to the clock afterwards. A failed restart does not change the exit code |
| `other copy replaced` | `/REPLACEOTHER` finished |
| `incomplete:` | What `/REPLACEOTHER` could not finish (code 20) |
| `restart withheld:` | The clock was not started: the managed launcher is still there, or the app file is not the one from this setup (code 20) |
| `startup:`, `template links:` | Whether the user's entry was moved to the installed copy, or left alone |
| `launcher file removed:` | One file of the managed launcher was removed |

Setup logs contain file paths, which include the user name. The app's own log is
`%LOCALAPPDATA%\ElevenClock-rs\logs\elevenclock-rs.log`.

## What is kept

| Item | Upgrade | Uninstall |
| --- | --- | --- |
| Preferences, presets, calendar themes and logs in `%LOCALAPPDATA%\ElevenClock-rs` | Kept | Kept |
| Startup choice (`ElevenClockRust` in the user's `Run` key) | Kept | Removed if it starts the installed app |
| `elevenclock:` template links | Kept | Removed if they open the installed app |
| Other files in the program folder | Kept | Kept |
| App files, Start menu shortcut | Replaced | Removed |

To erase a user's settings as well, delete `%LOCALAPPDATA%\ElevenClock-rs` after the
uninstall. Nothing else in this project needs that folder once the app is gone.

**Downgrade:** uninstall, then install the older version. Preferences saved by a newer
version can be unreadable for an older one. The older app then runs on its defaults and
cannot save changes until the newer version returns. The file itself is
[left untouched](design/preferences.md#compatibility-and-retained-fixtures).
For example, 0.4.0 cannot read preferences saved by later versions. Release notes name
the releases that change this.

## What users do themselves

- **First launch.** A silent install starts nothing. The user opens **ElevenClock-rs** from
  the Start menu, and Settings opens. After an upgrade, only a clock that was running is
  started again.
- **Startup.** Starting at sign-in is off until the user turns it on in
  **Settings > General > Start with Windows**. There is deliberately no setup option or policy for it. Do not
  write the `Run` value from your package. The rules are in [Startup](design/startup.md).

Tell users both steps. Without the second one, the clock is gone after the next sign-in.

## Switch from a managed or portable copy

By default, setup refuses to touch a managed copy and installs beside a portable one. To
take over from either, add `/REPLACEOTHER`:

```bat
ElevenClock-rs-<version>-x64-setup.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPP /REPLACEOTHER /LOG="%TEMP%\ElevenClock-rs-setup.log"
```

`/REPLACEOTHER` does not close a running app by itself, so a silent setup needs
`/CLOSEAPP` as well. On an account without another copy, it is a normal install.

| Situation | With `/REPLACEOTHER` |
| --- | --- |
| Managed copy | Becomes an installed copy. Setup removes the local launcher and the launcher's own files from the program folder |
| Clock that is running, managed or portable | Is closed. The installed copy starts instead |
| Startup entry or template links of the old copy | Point to the installed copy. Entries that this project did not write stay as they are. Setup never turns startup on, and an entry switched off in Windows stays off |
| Preferences, presets, calendar themes, logs and managed inventory | Kept. All copies already share them |

Know what stays behind:

- **Portable folders.** Setup never deletes one, because it can hold the user's own files.
- **Unknown portable copies.** Setup cannot find a portable copy that is not running and has
  no startup entry. The user can still start it by hand.
- **Shortcuts and logon scripts** that start a portable copy or the central launcher. Remove
  those you deployed. The central launcher refuses to run for an account with the installed
  copy, so a logon script no longer starts the clock.
- **The central share and its reports.** Setup does not touch them. Remove the share only
  when every account has moved.

If the portable copy is newer than the installer, the [downgrade limits](#what-is-kept)
apply.

What can go wrong:

- **A launcher is busy.** Setup waits up to about a minute for it. If it does not end,
  setup stops with code 7 and changes no files.
- **Setup fails before the new files are in place.** The old copy stays usable, and starts
  again if setup closed it.
- **The switch is not complete.** Setup ends with code 20, and the `incomplete:` line in the
  log gives the reason. Fix it and run the same command again. For a managed copy, the
  launcher normally stays until everything else has moved, so the
  [detection script](#detection) does not report the app as installed. For a portable copy,
  only the exit code shows it.
- **The clock is not running after code 20.** Setup does not start it while the launcher is
  there, because it would run as a managed copy. The second run does not start it either.
  Tell the user to start it from the Start menu.
- **The user starts the clock while setup is working,** by hand or by signing in. That clock
  does not stay open. The user starts it again afterwards.

## Replace the original ElevenClock

The [original ElevenClock](https://github.com/marticliment/ElevenClock) is a separate
product. This setup does not detect, close or remove it, with or without `/REPLACEOTHER`.
Both apps draw over the same taskbar clock, so they must not run together.

Remove the original with its own uninstaller. In Intune you can add it as a
[superseded app](https://learn.microsoft.com/en-us/intune/app-management/deployment/configure-win32-supersedence)
with *Uninstall previous version* turned on. Test its uninstall command separately, because
it belongs to another project.

Its settings are not imported, so users choose their format again. The
[migration guide](migration.md) shows what carries over.

## Network and update checks

Setup makes no network requests. The app makes none either, unless the user selects
**Check now** or turns on automatic checks, which are off by default. A check sends one
HTTPS request to `api.github.com` and does not use the system proxy. The app only shows that
a newer version exists. It never downloads or installs one.

To turn the checks off for every user of a PC, set this machine policy as an administrator
or SYSTEM:

```bat
reg add "HKLM\Software\Policies\ElevenClock-rs" /v DisableUpdateChecks /t REG_DWORD /d 1 /f
```

The app then hides the update controls and says "Update checks are turned off by your
organization." It needs no restart. Setup neither creates nor removes the value, so deploy
it separately. All values and their effect are in
[Machine policy](privacy.md#machine-policy), and what the app sends is in
[Update checks](privacy.md#update-checks).

## What users see after an update

Also after a silent update with update checks turned off, users are told what changed in
releases that have something to tell: a banner in Settings and an item in the clock's
menu, until they open or dismiss it, and for some releases one Windows notification.
Nothing opens by itself. No request is made until a user clicks; then their default browser
opens `https://tjorim.github.io/ElevenClock-rs/docs/whats-new/`, a page of the changes
without downloads. If your web filter blocks that address, the browser shows its own
error. Someone who has never opened Settings hears nothing of the update from 0.5.0, which
left no trace of its use, but does hear of later ones.

To turn off the notification for every user of a PC, set this machine policy as an
administrator or SYSTEM:

```bat
reg add "HKLM\Software\Policies\ElevenClock-rs" /v DisableWhatsNewNotification /t REG_DWORD /d 1 /f
```

It takes the same values as `DisableUpdateChecks`, which does not affect it. The banner,
the menu item and the **What's new** button stay. See
[Machine policy](privacy.md#machine-policy).

## Trust and AppLocker

The installer, the app and the uninstaller are not code-signed, so Windows may warn about
the download. The plan for signing is in the
[code signing policy](../README.md#code-signing-policy).

**Check the download.** Each release has a `SHA256SUMS.txt`. Compare its line for the
installer with the output of:

```powershell
Get-FileHash -Algorithm SHA256 '.\ElevenClock-rs-<version>-x64-setup.exe'
```

**AppLocker.** A publisher rule needs a signature, so use path or file hash rules for
executables. Three things must be allowed to run:

| What | Where |
| --- | --- |
| Setup | The folder your deployment tool runs it from |
| App and uninstaller | `%OSDRIVE%\Users\*\AppData\Local\Programs\ElevenClock-rs\*` |
| Temporary programs of setup and the uninstaller | The user's `TEMP` folder. The uninstaller [runs from a copy there](https://jrsoftware.org/ishelp/topic_uninstexitcodes.htm), and setup unpacks its main program there |

| Rule type | Consequence |
| --- | --- |
| [Path](https://learn.microsoft.com/en-us/windows/security/application-security/application-control/app-control-for-business/applocker/understanding-the-path-rule-condition-in-applocker) | Keeps working after upgrades. But users can write to these folders, so they can also run other programs from there. Do not allow the whole `TEMP` folder this way |
| [File hash](https://learn.microsoft.com/en-us/windows/security/application-security/application-control/app-control-for-business/applocker/understanding-the-file-hash-rule-condition-in-applocker) | Allows exactly one file, so it needs an update for every release |

AppLocker uses the Authenticode hash of a file. `SHA256SUMS.txt` has ordinary file hashes,
which you cannot paste into a rule. Create the rule from the files themselves, for example with
[`Get-AppLockerFileInformation`](https://learn.microsoft.com/en-us/powershell/module/applocker/get-applockerfileinformation).
Use AppLocker's audit mode in your pilot to find every program that needs a rule.

## Windows 11 deployment pilot

Run this pilot with your deployment tool on a stock Windows 11 machine and a signed-in
standard user. Record the Windows build, package versions, update policy and detection
result for each step. Use a disposable account for each combination with an existing copy.

| Start with | What to check |
| --- | --- |
| A clean account | Send a silent setup as the user. Confirm the deployment tool detects the uninstall entry and file version. Upgrade while the clock runs, roll back to the earlier setup and remove it. Detection should follow each change. |
| A portable and a managed copy, on separate accounts | Save a custom format and preset and choose startup. Deploy the installer with the replacement flags. Check the saved choices, sign out and back in, and verify one clock starts from the installed path. Repeat with startup off. |
| A newer portable copy | Save a format, exit the portable app and deploy the older installer. Check the fallback notice and that the preference file is kept. Reinstall the newer version and confirm the format returns. |
| A managed copy with a working cache | Make the share unavailable and sign in. The cached clock should start. Put a new version on the share, reconnect and start with the launcher. Confirm the update takes effect at the next start. |
| An account with administrator-managed updates | Set the machine policy in the pilot. Verify **Check now** and the automatic update option are unavailable and the Support page explains the policy. Deliver the next version through the deployment tool. |

[Detection](#detection), [switching copies](#switch-from-a-managed-or-portable-copy),
[managed update behavior](managed-deployment.md#how-updates-reach-users),
[machine policy](privacy.md#machine-policy)

## What has not been tested

The [installer test](https://github.com/tjorim/ElevenClock-rs/blob/main/scripts/test-rust-installer.ps1)
runs the silent commands on a GitHub-hosted Windows runner with a disposable account. It
covers detection, install, upgrade from 0.4.0 with the clock running, rollback and preference
recovery, refusal, timeout and uninstall.
A [second test](https://github.com/tjorim/ElevenClock-rs/blob/main/scripts/test-rust-replace.ps1)
runs `/REPLACEOTHER` on the released 0.4.0 managed and portable copies. The runner is
Windows Server with an administrator account, not a standard user's Windows 11 PC.

These have not been tried:

- Intune, Configuration Manager and every other deployment tool, including their detection
  rules, supersedence, and handling of variables and exit codes.
- The detection script and the PowerShell wrapper on this page.
- `/REPLACEOTHER` without `/VERYSILENT`, so with the wizard, and with a launcher on a real
  network share.
- AppLocker, Software Restriction Policies and App Control for Business.
- An install as SYSTEM or with another account's administrator rights.
- Roaming and non-persistent profiles.
- Removing the original ElevenClock with a deployment tool.

[Tested configurations](tested-configurations.md) lists what has run on real Windows PCs.
If you try one of these, please
[report the result](https://github.com/tjorim/ElevenClock-rs/issues).
