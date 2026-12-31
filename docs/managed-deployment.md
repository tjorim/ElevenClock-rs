# Managed deployment guide

For deployment managers who provide ElevenClock-rs to many users from one central location. It
covers the `…-managed.zip` release asset.

This is an organizational role, not a requirement to use a Windows administrator
account. The launcher, inventory summary tool and per-user app run without elevation.
Provisioning a central share and its permissions may require help from its owner.

## When to use it

[Choosing a package](choosing-a-package.md) compares the managed ZIP with the installer
and the portable ZIP.

Know the limits before you roll out:

- The running app is never replaced. A newer version is applied at the user's next start
  of the app, and it must first reach the PC: the launcher has to run once while the
  share is reachable (see [How updates reach users](#how-updates-reach-users)).
- Login startup is each user's own choice (see [Login startup](#login-startup)). A user
  who never turns it on has no clock after a reboot and no update at sign-in.
- Non-persistent and roaming profiles are not supported (see
  [Profiles and virtual desktops](#profiles-and-virtual-desktops)).

## How it works

The app never runs from the share. `elevenclock-rs-launcher.exe` does four things and
exits:

1. Finds the central copy of the app.
2. Copies it to the user's own `%LOCALAPPDATA%\Programs\ElevenClock-rs\` when it differs
   from the local copy.
3. Starts the local copy.
4. Exits.

The launcher has no window of its own, except one error message when it can neither
update nor start anything. It imports no networking libraries. If an administrator
enables [local inventory](inventory.md), a bounded helper
records a local snapshot after the app start attempt, before the launcher exits.

## What is in the managed ZIP

An `ElevenClock-rs/` folder with:

| File | Purpose |
| --- | --- |
| `elevenclock-rs.data` | The app, byte-identical to the `elevenclock-rs.exe` in the installer and the portable ZIP, stored under a `.data` name so nobody starts it from the share by accident |
| `elevenclock-rs-launcher.exe` | The launcher |
| `SHA256SUMS.txt` | The hashes of `elevenclock-rs.data` and the launcher; the launcher does not install a file that does not match its line |
| `README.txt` | User guide: launching, Settings, startup, updates, support and optional organization reporting ([source](../packaging/MANAGED-README.txt)) |
| `README-MANAGER.txt` | Deployment-manager guide: central deployment, inventory configuration and summary tool; this role does not require a Windows administrator account ([source](../packaging/MANAGED-MANAGER-README.txt)) |
| `LICENSE.txt`, `THIRD-PARTY-NOTICES.txt`, `RUST-COPYRIGHT.html` | Licenses and notices |

No configuration file is required for deployment. Administrators can optionally add
[`elevenclock-rs-launcher.json`](inventory.md#local-inventory-administrator-opt-in) beside the central
app to enable local inventory. The release's `SHA256SUMS.txt` (a separate download)
lists the ZIP's hash. The executables are not code-signed.

## Set up the central location

### Layout

Extract the ZIP's files to a folder on the share, for example:

```text
\\fileserver\apps\ElevenClock-rs\
    elevenclock-rs-launcher.exe
    elevenclock-rs.data         (or elevenclock-rs.exe)
    SHA256SUMS.txt
```

- **`elevenclock-rs.data`:** the managed ZIP ships the app under this name, so users who
  open the central folder find only the launcher to run. The launcher accepts
  `elevenclock-rs.exe` too (for example if you extract the app from the portable ZIP). The
  local copy is always called `elevenclock-rs.exe`. If both names exist, the `.exe` is used.
- **`SHA256SUMS.txt`:** shipped in the ZIP and checked by the launcher. It checks the app
  against the line that names the file (`elevenclock-rs.data` as shipped, or
  `elevenclock-rs.exe`), and itself against the line for `elevenclock-rs-launcher.exe`, and
  refuses a copy that does not match. Lines for other files are ignored, and a file without
  a line is not checked. When the listed hash already matches the local copy, the launcher
  does not read that central executable, which makes sign-in faster on a slow link. When it
  differs, the launcher reads the executable and copies it. Replace the list together with
  the app and the launcher: a stale list stops the update, and users keep their current
  copy. Extracting the whole ZIP always gives a matching set. If you change a file
  yourself, for example to sign it, update or remove its line. If the launcher does not
  match its line, `launcher.log` says "launcher on the share does not match its checksum
  list". When the local launcher does match the line, only the size of the central one is
  compared, so a replacement of exactly the same size goes unnoticed. A PC without a local
  launcher gets the one the user started, whatever the list says.
- **The launcher checks the app before copying it:** it must be an x64 program whose
  version information names ElevenClock-rs. Anything else is refused.
- **These checks are not a security boundary.** `SHA256SUMS.txt` sits on the same share as
  the app, and the version-information check only reads names. Together they catch
  corruption and mixed-up files, not tampering by someone who can write to the share.
  See Permissions below.

### Permissions

Give users **read-only** access to the launcher share and the NTFS folder containing
the executables. Limit write access there to the people who maintain the app, since
anyone who can replace those files can change what every user runs. The checksum list
and the version check do not protect against such a person. If the launcher is on
an existing share that grants users Change access, enforce read-only access to the
launcher folder through NTFS. See [setting up a reports subfolder](inventory.md#set-up-the-drop-box-folder).

### Trust for unsigned files

The executables are unsigned. Windows may warn when a user opens a program from a network
location that is not in the **Local intranet** zone, or from a download that carries the
internet mark.

- Add the share to the Local intranet zone, for example with the Group Policy *Site to
  Zone Assignment List* (*Windows Components > Internet Explorer > Internet Control Panel
  > Security Page*, zone value `1`). Use the host name your users open: an alias or the IP
  address is a different entry.
- Extract the downloaded ZIP after *Properties > Unblock*, or run `Unblock-File` on the
  extracted files, so the copies on the share do not keep the internet mark.

This is general Windows behavior and depends on your policies. It has not been tried on
your environment (see [Tested configurations](tested-configurations.md)).

## Roll out to users

Pick one way. Both end in the same state.

### A shortcut to the launcher

Give users a Start menu or desktop shortcut that points at
`\\fileserver\apps\ElevenClock-rs\elevenclock-rs-launcher.exe`. The source is then
"the folder the launcher was started from". The first launch copies the app and the
launcher to the user's profile (the README, license and notice files stay on the share)
and starts the clock.

### Push the launcher with a deployment tool

With Intune, SCCM or a script, copy `elevenclock-rs-launcher.exe` to a staging folder on
the machine (for example the tool's own cache; policy must allow it to run from there,
see [AppLocker](#applocker-and-software-restriction-policies)) and run it once with the
source named:

```text
elevenclock-rs-launcher.exe --source \\fileserver\apps\ElevenClock-rs
```

Run it **as the signed-in user**, not as SYSTEM or from an elevated process of another
account: the destination is per user (`%LOCALAPPDATA%`). The launcher copies itself next
to the app and remembers the source, so later starts, including the sign-in start, need
no argument. `--source` is only needed when the launcher is not started from the share.

Any other argument is passed on to the app unchanged.

## How updates reach users

- **When:** every time the launcher runs, which is a start from the shortcut or a sign-in
  start (see [Login startup](#login-startup)). If `SHA256SUMS.txt` lists the app, the
  launcher compares that hash with the local copy first and reads the central executable
  only when they differ. Without a list, it reads the executable and compares by SHA-256.
  It copies the central one if they differ.
- **Always the central version:** there are no user options and no "newer than" test. To
  roll back, put the older build on the share; users follow at their next launch.
  **Rolling back can cost users their settings.** If the newer build raised the
  preferences file version (v1 to v2 did), the older app cannot read the file: it runs on
  defaults and refuses to save until the newer build returns, and it leaves the user's
  file untouched ([Downgrade safety](design/preferences.md)). Check the release notes
  before you roll back; they name any release that changes the preferences version.
- **A running app is never replaced or restarted.** If the app is running, the launcher
  starts the exe, which brings the running copy's Settings to the front, and then, if the
  share is reachable, **stages** the central copy: it saves a verified copy beside the
  app (`elevenclock-rs.exe.staged-<sha-256>`) and leaves the running app alone. Nobody is
  interrupted.
- **Staged updates are applied at the next start.** When the launcher runs with the app
  not running, it updates from the share as usual. If `SHA256SUMS.txt` lists the staged
  copy, or the share is out of reach, it swaps in the staged copy instead (after checking
  it against the hash in its name). A sign-in on a slow link then does not wait for the
  same file again, and one without network still gets the update. A newer central copy
  replaces the staged one; a share rolled back to what is installed discards it.
- **Who still gets updates late.** The launcher has to run once while the share is
  reachable, either with the app not running or from a shortcut start while the app is
  running. A user who signs in off-network and never starts the app from the shortcut
  again, or whose launcher never sees the share, keeps their version. The remedy is to
  start the clock from the shortcut while connected; no exit is needed. Sleeping or
  locking the PC alone does not start the launcher.
- **No update prompts.** In a managed copy the app shows no update interface and never
  checks for updates itself. The status on the Support page shows "(managed by your
  organization)" after the version.
- **Safe copy:** the launcher writes a temporary file next to the destination, checks its
  hash and then replaces the old file in one step. A failed update leaves the working copy
  in place.
- **The launcher updates itself the same way:** the local launcher is refreshed from the
  central folder (or from the file the user started).
- **Moving the share:** a local launcher remembers the folder it last deployed from. After
  you move the files, users who start the launcher from the new location pick up the new
  source; for the others, run `--source <new path>` once.

## What users see after an update

A managed copy shows no update controls, but tells users what changed in releases that have
something to tell: a banner in Settings and an item in the clock's menu until they open or
dismiss it, and for some releases one Windows notification, typically at the sign-in that
installed the update. Only a click makes a request: the user's browser opens
`https://tjorim.github.io/ElevenClock-rs/docs/whats-new/`. Someone who has
never opened Settings hears nothing of the update from 0.5.0, which left no trace of its
use, but does hear of later ones. To turn off the notification for every user of a PC, set
`DisableWhatsNewNotification` (`REG_DWORD` 1) under
`HKLM\Software\Policies\ElevenClock-rs`; see
[Machine policy](privacy.md#machine-policy).

## Login startup

Users turn this on themselves in **Settings > General > Start with Windows**, as with the normal app. It is off
until they do, and there is no admin switch or Group Policy. A user who never enables it
has no clock after a reboot until they start it, and gets no update at sign-in. Tell users
to turn it on, or deploy the shortcut so that starting it is easy.

In a managed copy the app registers the **local launcher** (`elevenclock-rs-launcher.exe
--startup`) in its `ElevenClockRust` Run value, so every sign-in also checks for an update.
The `--startup` start is quiet: no Settings window and no message boxes, only the log.
The details are in [Startup](design/startup.md#managed-mode-the-launcher-is-the-registered-program).

## Template links

The website's **Open in ElevenClock-rs** button needs the `elevenclock:` links to be
registered. The launcher registers them for the user's local copy the first time it sets
that copy up, and once for a copy that was deployed earlier. It does this only once: a
user who turns **Open template links** off, on the **General** page of Settings, keeps them
off, also after updates. It leaves another copy's or program's registration as it is. A failure is logged, does
not stop the clock and is tried again at the next start. Only the user's own registry
(`HKCU`) is written. There is no setting to turn the default off. The details are in
[Templates](design/templates.md#windows-link-registration).

## Offline behavior

The launcher probes the central folder for about 3 seconds. The checksum list and, when
no list names a different hash, the executable itself get the same limit. When the list
shows that the local copy must change, or there is no local copy yet and a list is
present, reading the executable may take about 30 seconds, so a slow link still updates.

| Situation | Result |
| --- | --- |
| Central folder reachable, app not running | Updated if different, then started |
| Central folder reachable, app running | Started (brings Settings forward), the central copy is staged for the next start |
| Central folder unreachable, local copy exists | A staged update, if there is one, is applied; the local copy starts quietly |
| Central folder unreachable, no local copy (first run) | One message: the central copy cannot be reached, connect to the company network or VPN and try again |
| Central app invalid or fails its checksum | The local copy starts if there is one; otherwise one message asking the user to contact the administrator |
| Copying fails (full disk, locked file) | Same: the local copy starts if there is one |

## Profiles and virtual desktops

The Run value for login startup lives in the registry, which roams with a roaming
profile. The app and the launcher live in `%LOCALAPPDATA%`, which does not. On a second
PC, or on a virtual desktop whose profile is not persistent, the Run value can point at
a launcher that is not there, and nothing deploys it again. These setups are not
supported and have not been tried (see [Tested configurations](tested-configurations.md)).
If you must use one, start the launcher from the share at every sign-in, for example
with a logon script, and do not rely on login startup from Settings.

## Do not mix installs

A user must not have the installed app and a managed (or portable) copy at the same time.

- Managed copies use the **same folder as the installer**
  (`%LOCALAPPDATA%\Programs\ElevenClock-rs`).
- The launcher refuses to run while the installer's copy exists for the account, and the
  installer refuses to run while a managed copy is there.
- To switch to a managed copy, uninstall the installed one first in **Windows Settings >
  Apps**.
- To switch from a managed copy, use the installer's `/REPLACEOTHER` flag, below. Or run
  `elevenclock-rs-launcher.exe --uninstall` and then install; that drops the user's
  startup choice.

The app does no detection of this, so keep to one kind of copy per user.

## Switch users to the installer

Setup refuses while a managed copy is present, unless it is started with `/REPLACEOTHER`.
Run it as the signed-in user, not elevated and not as SYSTEM:

```bat
ElevenClock-rs-<version>-x64-setup.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPP /REPLACEOTHER /LOG="setup.log"
```

It closes a running clock (only with `/CLOSEAPP` when silent), installs the app, removes the
launcher, its `source.txt`, `template-links.txt` and staged copies, and starts the clock again if it was running.
Login startup stays as the user had it, but starts the app directly. Preferences, presets,
logs and the inventory folder stay. As every installation does, setup registers the
`elevenclock:` links, also for a user who had turned them off. The same command replaces a portable copy. Exit codes
and details are in
[Switch from a managed or portable copy](installer-deployment.md#switch-from-a-managed-or-portable-copy).

- **Keep the share until every account has moved.** Accounts that have not still update
  from it. Setup does not touch the share or its reports, and a switched account
  sends no more reports.
- Remove shortcuts and logon scripts that start the central launcher yourself. After the
  switch it only shows that ElevenClock-rs is already installed, so it cannot switch the
  account back, and it does not start the clock. Users who relied on a logon script turn on
  startup in Settings.
- Exit code 20 means that the switch is not complete: the launcher could not be removed,
  startup or template links could not be moved, or the app file changed during setup. The
  `incomplete:` line in the log says which. Fix the cause and run the same command again.
- A user who signs in while setup is working may have to start the clock by hand once.
- Updates no longer come from the share, so deploy new versions with your own tool. The
  installed app gets the update controls in Settings. Automatic checks are off by default,
  but a user who turned them on earlier, in a portable or installed copy, gets them back. To
  prevent that, set the [machine policy](privacy.md#machine-policy) before
  the switch.

## Where things are on a client

| What | Where |
| --- | --- |
| App, launcher, the launcher's state files (`source.txt`, `template-links.txt`) and a staged update (`elevenclock-rs.exe.staged-<sha-256>`) | `%LOCALAPPDATA%\Programs\ElevenClock-rs\` (the folder an installed copy uses) |
| Preferences | `%LOCALAPPDATA%\ElevenClock-rs\` |
| Calendar themes the user added | `%LOCALAPPDATA%\ElevenClock-rs\themes\` |
| App log | `%LOCALAPPDATA%\ElevenClock-rs\logs\elevenclock-rs.log` |
| Launcher log | `%LOCALAPPDATA%\ElevenClock-rs\logs\launcher.log` |
| Startup entry | `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, value `ElevenClockRust` (the same value as for a normal copy) |

Nothing is written under `HKLM` or `Program Files`, and there is no service or scheduled
task. No elevation is needed.

## Remove it

Run the launcher from the **central folder** (not from the user's copy):

```text
\\fileserver\apps\ElevenClock-rs\elevenclock-rs-launcher.exe --uninstall
```

It removes the app, the launcher, its state files, a leftover `.old` launcher and any
staged copy (`*.tmp-*` of the app or launcher) and a staged update from the user's folder, and removes the `ElevenClockRust` Run value and the `elevenclock:` registration if they start that copy. The
folder itself, **preferences and logs are kept**. It shows no window, so use the exit code
and `launcher.log`. `--uninstall` does not combine with other arguments, and it does
nothing while the app is running (exit code 6): the user exits the clock first, through
Settings or the tray menu.

The launcher cannot delete itself while it runs. If the local launcher started the
uninstall, it removes everything else, then reports exit code 6 and leaves
`elevenclock-rs-launcher.exe` in the folder. Run `--uninstall` from the central copy
instead. If it is too late for that, delete `elevenclock-rs-launcher.exe` from
`%LOCALAPPDATA%\Programs\ElevenClock-rs` by hand, once the clock and the launcher have
exited. A leftover launcher keeps any app copy in that folder in managed mode (see
[Do not mix installs](#do-not-mix-installs)): it shows no update controls.

## AppLocker and Software Restriction Policies

If policy only allows programs from approved folders, these locations need a rule:

- the **central folder**, for `elevenclock-rs-launcher.exe` when users start it from the
  share;
- the **staging folder** the deployment tool runs the pushed launcher from, for its first
  run only;
- the **local folder**, `%LOCALAPPDATA%\Programs\ElevenClock-rs\*`, for the app and the
  launcher the Run value starts. An AppLocker path rule can use the wildcard path
  `%OSDRIVE%\Users\*\AppData\Local\Programs\ElevenClock-rs\*`.

The files are unsigned, so a publisher rule cannot match them. Use path rules, or a file
hash rule for each release (created from the files themselves: AppLocker uses the
Authenticode hash, not the file hashes in `SHA256SUMS.txt`), which then needs
updating with every update. If a policy blocks the app, the launcher still copies it, but
starting it fails (typically exit code 5 and the "could not be started" message).

None of this has been tried against a real AppLocker or Software Restriction Policies
setup. See [Tested configurations](tested-configurations.md).

## Troubleshooting

### Messages users can see

| Message | Cause and fix |
| --- | --- |
| "ElevenClock-rs is already installed for this account; uninstall it first…" | The installer's copy exists. Uninstall it, then start the launcher again |
| "…the central copy cannot be reached and this PC has no local copy yet…" | First run without access to the share. Connect to the network or VPN |
| "…the central copy is not a valid ElevenClock-rs program…" | The file on the share is not the app: wrong file, truncated copy, or a stale `SHA256SUMS.txt` |
| "…copying it to this PC failed…" | The disk is full, or the file in the user's folder is locked. See `launcher.log` |
| "ElevenClock-rs could not be started." | The local app did not start, for example blocked by policy |

### Exit codes

Useful for scripts and deployment tools.

| Code | Meaning |
| --- | --- |
| 0 | Done: the app was started, or `--uninstall` finished |
| 1 | Unexpected internal error |
| 2 | Wrong arguments (for example `--source` without a folder, or `--uninstall` with other arguments) |
| 3 | Refused: the installer's copy is present |
| 4 | No copy to start: the central copy could not be used and there is no local one |
| 5 | The local app could not be started |
| 6 | `--uninstall` did not finish: the app is running, or a file or the Run value could not be removed |

### Logs

`launcher.log` (and `launcher.1.log`, `launcher.2.log`) is in
`%LOCALAPPDATA%\ElevenClock-rs\logs\`. It has one line per decision and no paths or user
names. Typical lines: `updated`, `unchanged`, `skipped: running`, `source unreachable`,
`source invalid: …`, `using the local copy`, `launcher updated`, `source recorded`,
`refused: installed copy`, `started`, `start failed: …`; with staging, `update staged`,
`staging: already staged`, `staging: the local copy is current`, `staging failed: …`,
`staged update applied` and `staged update damaged: removed`. Read them in that order for
one launch.

### Diagnostics in the app

**Settings > Support > Copy diagnostics** shows `Managed: yes` and
`Startup: launcher` (or `off` / `stale`) for a managed copy. The report never includes a
path. See [Diagnostics](design/diagnostics.md).

## Local inventory (administrator opt-in)

The managed launcher can record a local inventory of installations, and send it to a
folder of yours. It is off until you turn it on. See [Inventory and reports](inventory.md).

## Related

- [Privacy and machine policies](privacy.md)
- [Startup](design/startup.md) and [Diagnostics](design/diagnostics.md)
- [Inventory and reports](inventory.md)
- [Releasing](releasing.md), for what the managed ZIP contains and how it is tested
- [Tested configurations](tested-configurations.md)
