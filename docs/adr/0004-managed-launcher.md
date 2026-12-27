# ADR 0004: managed launcher that deploys a local copy from a central source

Date: 2026-10-28. Builds on [ADR 0002](0002-same-executable-discovery-helper.md), which
requires the app executable to be a local file.

## Context

Companies that deploy the app centrally want one source of truth, such as a file share,
without every user running the GUI app straight from it. Running from the share is
undesirable:

* it starts slower;
* the share may be unavailable, including when users are off the intranet or VPN;
* the exe is hard to replace while users run it;
* Windows trust and execution rules differ for network locations;
* login startup needs a stable local path.

The taskbar discovery helper restarts the same exe file (ADR 0002), so the exe must be
local. People installing the app themselves use the normal installer or the portable
ZIP and never see the launcher.

## Decision

A small, separate launcher executable, shipped in a managed ZIP only, gives admins
**one central source** while users always run a **local executable**. It resolves the
source, refreshes the local copy when that is safe, starts the app and exits.

### Responsibilities

* **Launcher:** resolve the source, update the local copy when it is safe, start the
  app and exit. It runs no GUI of its own, apart from an error message box when it can
  neither update nor start anything.
* **App:** the **same exe** as the portable ZIP. It already enforces single instance
  per user and session, and a second launch brings Settings to the front
  (`instance.rs`, `WM_SHOW_SETTINGS`), so the launcher does **not** duplicate that
  logic. In managed mode the app shows no update UI and never checks or updates itself.

### When updates happen: only at launch and login

* The local copy is refreshed **only when the launcher runs**: a manual launch
  (shortcut), or a login start after a sign-in or reboot through the app's Startup
  option (below).
* **The app is never restarted to apply an update** while it runs. A machine that stays
  signed in keeps its version until the next launch or login. This was chosen over
  in-session restarts so users are not interrupted.
* If the app is already running when the launcher runs, the launcher does not replace
  it: it starts the exe, which brings the running copy's Settings to the front, and
  then, if the central copy is reachable and valid, **stages** it as
  `elevenclock-rs.exe.staged-<sha-256>` beside the app (hash-verified, never touching
  the running exe). At the next launcher run with the app not running, the normal
  refresh happens and obsoletes the stage; if the share cannot be reached, the staged
  file is verified against the hash in its name and as an app, and swapped in, so an
  off-network sign-in still gets the update. A changed central copy replaces the stage,
  a central copy equal to the local one discards it, and `--uninstall` removes it. Both
  rules above hold: the running exe is never replaced and the app is never restarted.
* **Always the central version, no options:** if the central copy differs from the
  local one, it is copied. There is no user-facing switch. The comparison is by
  SHA-256, not "newer", so admins can roll back by deploying an older build.

### Configuration: no admin config file

* **Source:** the folder the launcher was started from, which is automatic when users
  open it from the share. `--source <path>` exists only for when IT pushes the launcher
  directly to the machine instead.
* **Destination, fixed and per user:** `%LOCALAPPDATA%\Programs\ElevenClock-rs\`, the
  **same folder the installer uses**, with no override and no "managed" in the name. A
  shared, user-writable machine folder (for example `C:\Localdata`) is not supported:
  one user could tamper with the exe another user runs, and one user's running copy
  would block everyone's updates.
* The launcher **copies itself next to the app** and writes **one small state file of
  its own** there (for example `source.txt`) recording the source, so the local launcher
  knows where to look at login. Admins never create or edit it.
* The source file name is `elevenclock-rs.exe` or `elevenclock-rs.data`. The managed ZIP
  ships the `.data` name, so users cannot run the app from the share by accident. The
  local copy is always `elevenclock-rs.exe`. The managed ZIP also ships a
  `SHA256SUMS.txt` with the app's hash, which the launcher checks.

### Mixing installs is unsupported, and enforced both ways

The installer and the launcher use the same folder, so they must never both manage it.
Refusal is the default on both sides; the installer has one explicit exception,
[`/REPLACEOTHER`](#replacing-a-managed-copy-2026-12-24):

* **Launcher:** refuses to deploy, with a clear message, when the installer's uninstall
  entry `HKCU\…\Uninstall\{97911B67-52D7-4D9B-B833-29303BC540A7}_is1` exists.
* **Installer:** refuses to install, with a clear message, when
  `{app}\elevenclock-rs-launcher.exe` exists (a managed copy is present). Implemented in
  `ElevenClock-rs.iss`.
* The readmes and the admin guide say so. The app itself does no detection.

### Update rules

* **Never replace the exe while the app is running**, and do not use the "rename the
  running exe" trick either. A running app restarts its own exe path for discovery, so a
  swapped file would pair an old app with a new helper. Detect a running app through the
  per-user instance mutex (`InstanceNames::for_user`) or the host window class.
* **Copy safely:** create a temporary file next to the destination, verify its hash
  against the source, then replace atomically with
  `MoveFileExW(REPLACE_EXISTING | WRITE_THROUGH)` (the same pattern as the preferences
  store). Clean up temporary files on failure.
* **Validate the source** before copying: an x64 PE file whose version info names
  ElevenClock-rs. Refuse anything else. Optionally check a `SHA256SUMS.txt` next to the
  source. When that list names the app, compare its hash with the local copy first and
  read the executable only when they differ. Without a usable list, keep reading the
  executable as before.
* **Reachability:** probe the source on a worker thread with a timeout of about 3 s. An
  unreachable UNC path can hang for 20 s or more. If it is unreachable, start the
  existing local copy quietly. If there is no local copy, show one clear error. When a
  checksum list already shows that a copy is needed, reading the executable may take
  about 30 s, so a slow link updates instead of being treated as unreachable.
* **Self-update:** the launcher refreshes its own local copy too. It never starts itself
  again, so rename-and-replace is acceptable here.

### Login startup: the user's choice in the app's Settings

* Startup stays exactly as today: the **Startup option in Settings**, turned on and off
  by the user, stored in the app's own `ElevenClockRust` Run value, with the existing
  reconcile and repair flow (`startup.rs`). There is no launcher-owned Run value and no
  admin flag.
* **Managed mode:** when enabling startup, the app checks for
  `elevenclock-rs-launcher.exe` **in its own folder**. If it is there, the Run command
  becomes `"<folder>\elevenclock-rs-launcher.exe" --startup`, so every login start goes
  through the launcher and picks up updates. Otherwise the app registers itself as
  today.
* Only a fixed file name in the app's own folder is considered, never a path from config
  or the environment.
* The launcher passes `--startup` through so the app starts quietly.

## Rejected alternatives

* **Running the exe directly from the share:** the reasons in Context.
* **A silent per-user installer driven by a script, or a separate managed installer:**
  installer prompts, a check that blocks while the app runs, execution-policy issues,
  and two installers sharing one AppId.
* **A PowerShell launcher:** execution policy, a console window flash, and it cannot be
  tested in CI.
* **Reusing the app exe in a "launcher" role:** the whole app would run from the share
  again.
* **A launcher-owned Run value registered by admins:** it splits startup between two
  places.
* **A separate managed build without update code:** one exe for portable and managed is
  simpler, and in managed mode the update code is never used.
* **Restarting the running app when a new central version appears:** it interrupts
  users. Launch and login are enough.
* **An admin-authored source/destination configuration:** the source is implied by
  where the launcher runs, and the destination is fixed. The later local inventory
  extension below adds an optional file for collection opt-in only.
* **A separate `ElevenClock-rs-managed` folder:** not wanted in the name. The mutual
  refusal rule protects the shared folder instead.

## Rules this changes

These take effect with the implementation, not with this record, because the docs
describe the app as it is now. Each lands in the pull request that makes it true:

* **Launcher crate (#94):** `AGENTS.md` and `docs/contributing.md` change "Only
  `clock-app`'s release executable ships" to "the app, plus the launcher in the managed
  ZIP only".
* **Packaging and managed mode (#96):**
  * `docs/design/startup.md`: in managed mode the registered command may point at the
    sibling launcher. The rule that only the app's own `ElevenClockRust` value is
    written, and only on explicit user action, is **unchanged**.
  * `docs/releasing.md` ("Identity and ownership"): the install folder is shared by the
    installer and managed copies, with the mutual refusal rule above.
  * `ElevenClock-rs.iss`: the installer-side refusal.
* **Diagnostics (#94, #96):** the launcher logs to a bounded file under
  `%LOCALAPPDATA%\ElevenClock-rs\` using the same redaction rules. The app's diagnostics
  say "managed: yes/no" and whether startup targets the app or the launcher, without
  paths.
* **Admin guide (#99).**

Part of #88. Implemented in #94 and #96.

### Replacing a managed copy (2026-12-24)

Setup started with `/REPLACEOTHER` converts a managed copy into an installed copy
instead of refusing. Without the flag the refusal above is unchanged, interactive and
silent. The launcher has no such exception: it still refuses when the uninstall entry
exists, so it cannot switch an account back.

* **Only the fixed folder is converted.** A launcher in any other folder, for example the
  central one passed with `/DIR`, still means refusal.
* **Setup holds the app's per-user instance mutex** from before the first file change
  until the launcher is gone. Every released launcher claims that mutex before it replaces
  the app, itself or `source.txt`, and leaves them alone when it is taken, so this needs no launcher
  change and works with 0.4.0. Setup waits for a launcher that already holds it.
* **Order:** app files, uninstall entry, startup and template links, launcher files.
  Failure before the uninstall entry leaves a managed copy. From the entry on, every new
  launcher refuses; startup moves first so that an interruption does not leave sign-in
  with a launcher that refuses.
* A launcher that started before the entry existed can still save a staged update, so
  setup removes the launcher's files, by exact name, until no launcher runs in the
  session. It then checks the installed app against the hash it was built with. This also
  covers the moment in which setup has deleted the old app file but not yet put the new
  one in place, when a launcher sees no local copy and would deploy one.
* A launcher file that cannot be removed is a reported failure (exit code 20), and a
  second run finishes the switch. If startup or template links cannot be moved, setup keeps
  the launcher and reports the same failure, so that deployment tools do not see a complete
  switch. An app that fails the hash check is not started.
* The app is the last file setup replaces, so a failure on another file leaves the old one.

Accepted limits: setup recognises a running launcher by name and in its own session. A
central launcher that was renamed, or one of the same account in another Windows session,
can still write after setup has finished, if it started before the uninstall entry existed.
At worst that leaves a staged copy or, from another session, the managed copy's files.
Running setup again repairs it.

Rejected: writing the uninstall entry before the files, because an interrupted setup would
then leave a managed copy whose launcher refuses; and running `--uninstall`, because it
removes the startup choice and the app before the new files are in place.

### Local inventory extension (2026-11-03)

Administrator opt-in is an optional `elevenclock-rs-launcher.json` beside the central app
and launcher, writable only by the deployment administrators. This intentionally extends
the original "no admin config file" decision for inventory only: source, destination and
startup rules stay as above. [Inventory and reports](../inventory.md#local-inventory-administrator-opt-in) describes how
it works and what it records. What was decided:

* The configuration is not copied or cached on the PC, so a missing, invalid or
  unreachable file disables collection and administrators can revoke it centrally. No HKLM
  policy or administrator rights are needed.
* Collection runs in a job-owned, deadlined helper of the local launcher, after the app
  start attempt, so it delays reporting and never the clock. The app itself owns no
  inventory timer or resource.
* The optional central drop box takes one file per installation in a create-only folder,
  because every account may report and no folder can be provisioned per user. The summary
  command therefore believes a flat report only when the file's owner is the SID inside it.
* The central release version or hash is not collected, so update progress is each
  installation's own version relative to the newest version observed.
* The same shipped launcher summarizes the reports: no additional executable, runtime,
  service or scheduler. No app monitoring, crash collection or event history.

### Template links on by default (2026-12-27)

The launcher now changes one thing by itself besides deploying: it registers the
`elevenclock:` links of the local app, so that the website's **Open in ElevenClock-rs**
button works without a step that users did not find.

* After a successful app start, when `template-links.txt` is missing beside the app, the
  launcher writes that file and registers the links under `HKCU` if nothing is in the
  way. It is the same per-user registration that the installer and Settings write.
* The file records that the decision was made, whatever it was: registered, already on,
  or left to another copy or program. So the launcher writes links at most once, and a
  user's **off** survives updates. The file is written first, so that an interruption
  leaves links off rather than turning them on again later. A failed registry write
  removes it, and the next start tries again.
* The record is the launcher's own, not an app preference: the launcher does not write
  preferences.
* `--uninstall` removes the file with the app, and `/REPLACEOTHER` removes it with the
  launcher's other files.
* Failures are logged only. Startup stays the user's choice, unchanged.

Rejected: registering on every run, which would undo the user's choice; a value in the
app's preferences; and taking over an entry whose program is gone, which stays a user's
action in Settings.

