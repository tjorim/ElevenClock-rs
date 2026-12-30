# The managed launcher

For developers. Why there is one is in
[decisions](../decisions.md#managed-deployment-through-a-launcher). What it does for
administrators and users, with offline behavior, messages, exit codes and limits, is in the
[managed deployment guide](../managed-deployment.md). This page holds the rules to keep.
The code is in `clock-launcher`.

## Responsibilities

The launcher finds the source, refreshes the local copy when that is safe, starts the app
and exits. Its only interface is an error box when it can neither update nor start
anything. It does not repeat what the app does: the app already runs once per user and
session, and a second start brings its Settings to the front. The app is the same
executable as in the portable ZIP, and is in managed mode when the launcher's file is in its
own folder.

## Source and destination

- The source is `--source <folder>`, else the folder the launcher was started from, else
  (for the local launcher) the folder it recorded in `source.txt`.
- The destination is fixed and per user, `%LOCALAPPDATA%\Programs\ElevenClock-rs`, the
  folder the installer uses. A shared folder that users can write to is not supported: one
  user could change what another runs, and one running copy would block everyone's updates.

## Updating

- The local copy changes only when the launcher runs.
- The central version always wins. It is compared by SHA-256, not by being newer, so an
  older build rolls users back.
- **Never replace the executable of a running app**, also not by renaming it: the app starts
  its own path for discovery, so an old app would get a new helper. A running app is
  detected by the per-user instance mutex, which the launcher holds while it replaces the
  file.
- While the app runs, the new copy is staged beside it as
  `elevenclock-rs.exe.staged-<sha-256>` and swapped in at a later start, also off the
  network.
- A copy goes to a temporary file, its hash is checked, and it replaces the old file with
  `MoveFileExW(REPLACE_EXISTING | WRITE_THROUGH)`.
- The source must be an x64 PE whose version information names ElevenClock-rs. That and
  `SHA256SUMS.txt` catch mistakes, not someone who can write to the share.
- An unreachable network path can block for 20 s or more and cannot be cancelled, so the
  source is read on a worker thread with a timeout.
- The launcher refreshes itself too. It never starts itself again, so renaming the running
  file is fine there.
- **Keep the launcher in `SHA256SUMS.txt`.** The app waits for the refresh of the launcher,
  so without its line every sign-in reads the whole launcher from the share first. A list
  without that line must keep working: older ZIPs have none.
- A central launcher that does not match its line never replaces a local one. A first copy
  still gets the running launcher: without one beside it, the app is not in managed mode
  and never looks at the share again.

## Sharing the folder with the installer

The launcher refuses to run when the installer's uninstall entry
`HKCU\…\Uninstall\{97911B67-52D7-4D9B-B833-29303BC540A7}_is1` exists, and setup refuses when
`elevenclock-rs-launcher.exe` is in its folder. The app detects nothing. The one exception
is `/REPLACEOTHER`, [below](#replacing-a-managed-copy).

## Startup, template links and inventory

- Sign-in startup stays the user's choice in the app, which
  [registers the launcher](startup.md#managed-mode-the-launcher-is-the-registered-program).
  There is no Run value of the launcher's own, and `--startup` is passed on to the app.
- The launcher turns [template links](templates.md#windows-link-registration) on once.
- [Inventory](../inventory.md) is off unless a file beside the central app turns it on. The
  file is never copied or cached, so removing it or the share ends collection, and no `HKLM`
  value or elevation is needed. A helper in a job, with a deadline, collects after the app
  has started, so reporting never delays the clock. The app has no inventory code. The
  summary is made by the same launcher: there is no other program, service or scheduled
  task, and no app monitoring, crash collection or event history.

## Replacing a managed copy

Setup started with `/REPLACEOTHER` turns a managed copy into an installed one. The launcher
has no such exception, so it cannot switch the account back.
[Releasing](../releasing.md#replacing-a-managed-or-portable-copy) has what setup may remove;
this is why it works in this order.

- Only the fixed folder is converted. A launcher anywhere else still means refusal.
- Setup holds the app's per-user instance mutex from before the first file change until the
  launcher is gone. Every released launcher claims that mutex before it replaces the app,
  itself or `source.txt`, so this works with all of them. Setup waits for a launcher that
  holds it.
- The order is app files, uninstall entry, startup and template links, launcher files. A
  failure before the entry leaves a managed copy. From the entry on, every new launcher
  refuses, so startup moves first: an interruption does not leave sign-in with a launcher
  that refuses.
- A launcher that started before the entry existed can still save a staged update, and in
  the moment without an app file it sees no local copy and would deploy one. So setup
  removes the launcher's files, by exact name, until no launcher runs in the session, and
  then checks the installed app against the hash it was built with.
- A launcher file that cannot be removed, or a startup or template link that cannot be
  moved, is a reported failure (exit code 20) that a second run finishes. In the second case
  the launcher stays, so deployment tools do not see a complete switch. An app that fails
  the hash check is not started. The app is the last file that setup replaces, so a failure
  on another file leaves the old one.
- **Accepted limits:** setup recognizes a running launcher by name and in its own session. A
  renamed central launcher, or one in another Windows session of the same account, that
  started before the entry existed can still write after setup ends. At worst that leaves a
  staged copy or, from another session, the managed copy's files. Running setup again
  repairs it.
