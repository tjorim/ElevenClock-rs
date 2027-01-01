# Packaging and releasing

For maintainers. A release is an unsigned GitHub release with four assets: the installer,
the portable ZIP, the managed ZIP and `SHA256SUMS.txt`. The source is the tagged commit. The
[code signing policy](../README.md#code-signing-policy) describes the planned signing.

## From a support report to a fix

1. Ask for the version, installation type (installer, portable or managed), Windows build
   and what happened immediately before the problem. Ask the user to paste **Support >
   Copy diagnostics** into the issue if they choose to share it. A managed user should send it
   to their IT team. For Blurt and SlickClock, use their linked command-bar report form.
2. Keep any installer logs, screenshots or crash dumps private until they have been reviewed.
   Setup logs can include account names and paths. A command-bar library, history or Notes
   file can contain private text and commands. Reproduce with a minimal example in a
   disposable account where possible. [Diagnostics privacy rules](design/diagnostics.md#privacy)
3. Give the user a way to recover while the fix is being tested. Pause or exit the overlay
   to bring back the Windows clock. For a missing overlay, use the taskbar and display
   checks in the user guide. For a failed install or a managed copy that is offline, follow
   the instructions for that distribution. [User guide](user-guide.md#when-something-is-wrong),
   [installer codes and logs](installer-deployment.md#exit-codes-and-logs),
   [managed offline behavior](managed-deployment.md#offline-behavior)
4. Record the steps and expected result, then reproduce on the reported version and the
   candidate. Keep installer and managed validation on disposable accounts, and retain
   the CI run links and any physical Windows evidence in the pull request.

## Publishing a release

The maintainer needs permission to merge to `main`, push a release tag, manage releases
and run GitHub Actions. A clean Windows 11 x64 standard-user account is needed for the
final validation. Use the repository's existing release workflow for publishing.

1. Add a `### Version <version>` entry under `## ElevenClock-rs` in the
   [changelog](../CHANGELOG.md), written for the
   people who use the app. Set `version` in the root `Cargo.toml`, and decide what
   [users hear of it](design/settings.md#whats-new-after-an-update) in
   `crates/clock-windows/src/whats_new.rs`: set `NOTES_VERSION` to this version if it has
   changes worth listing, and `HIGHLIGHT_VERSION` too if they are worth a Windows
   notification; otherwise leave them.
2. Call out under *For administrators* in What's new a release that raises the preferences
   file version. An older app cannot read the newer file, so rolling back (also a managed
   deployment that puts an older build on the share) leaves users on defaults, unable to
   save, until they return to the newer build.
3. Merge all of it to `main`. Until the release is published, the website shows the page
   only under [Next](../site/README.md#versions).
4. Rehearse on the intended commit. Run [Rust CI](../.github/workflows/rust-ci.yml) and
   [packaging](../.github/workflows/rust-release.yml) on that ref before tagging. On clean
   Windows 11 x64, install the candidate as a standard user, exercise its clock and calendar,
   and start the portable and managed copies on separate accounts. Run the lifecycle tests
   below if the release changes installer, startup or managed behavior. Record the commit,
   the CI run and any checks that required a Windows desktop.
5. Tag the merge commit and push the tag:

   ```sh
   git tag vX.Y.Z && git push origin vX.Y.Z
   ```

6. `rust-release.yml` checks the tag against the workspace version, builds in
   `-Mode Distribution`, runs the installer, managed ZIP and replacement tests and creates
   the release, with the What's new section as notes. A version without a section stops
   before the build. If the run failed, check whether a release was created. Fix and rerun
   an unpublished candidate. If the failure requires a different commit, replace only an
   unpublished tag after coordinating with other maintainers.
7. Download the public assets from the release, check them against `SHA256SUMS.txt` and
   verify that the published version and notes match the tag. Check the Website run that follows. It
   [puts the new release at the main address](../site/README.md#versions) and keeps the
   previous one under its version number; if any version fails to build, the website stays
   as it was. If the release workflow fails after the release is created, start the Website
   workflow by hand on `main`.

**Keep the release notes and the asset list short.** The app's update check reads at most
64 KiB of the `releases/latest` response, which includes the notes and every asset; a larger
response is a silent "Couldn't check for updates" on every installed copy
([update checks](design/update-check.md#the-request)). The publish job fails above 32 KiB. After editing
the notes by hand, check the size:

```sh
gh api repos/tjorim/ElevenClock-rs/releases/latest | wc -c
```

## Build and artifacts

On native Windows with MSVC/SDK, stable Rust, Python 3.11+ and
[Inno Setup 6.7.3](https://jrsoftware.org/isdl.php), from the repository root:

```powershell
cargo fetch --locked
./scripts/package-rust-release.ps1
```

The output directory must be new (`-OutputDirectory dist/name` chooses another); `-Python`
and `-Iscc` take paths. Keep unrelated nonignored files out of a packaging checkout.
`-Mode Distribution` rejects a dirty checkout and a packaging readme that says
"Distribution is blocked". Pull requests and manual runs of `rust-release.yml` build in
Development mode with read-only permissions and upload the candidates and symbols; only a
`v*` tag publishes. For manual validation run `rust-ci.yml` and `rust-release.yml` against
the same ref.

The packages link the static CRT. To rebuild a release, check out the tag and run:

```powershell
$env:RUSTFLAGS = '-C target-feature=+crt-static'
cargo build -p clock-app --release --target x86_64-pc-windows-msvc --locked
```

This is not a byte-for-byte reproducibility guarantee.

Rules for the artifacts (the build gates are in `scripts/rust-release.py`):

- The managed ZIP stores the app as `elevenclock-rs.data`, so nobody runs it from the
  share. There is no managed installer. The launcher is only in the managed ZIP, and has no
  network imports.
- The readmes come from `packaging/`.
- The PE gate rejects non-x64 or console binaries, dynamic CRT imports and unknown DLLs;
  delay imports need review. Static CRT avoids an elevated VC redistributable installer.
  Import inspection does not prove a clean launch (COM and DirectWrite load more), so test
  on stock Windows 11 x64 without VC runtimes, Python or Qt. A missing runtime or an admin
  requirement is a release blocker. No prerequisite installer is run.
- Every package carries the license and the third-party notices for its build
  ([dependencies](dependencies.md), [licensing](licensing.md)). The managed ZIP
  includes the launcher's notices. CI audits the full workspace, including test
  dependencies. The command bar jobs provide separate Blurt and SlickClock
  development artifacts with their own notices.
- Symbols stay a workflow artifact with default retention, so crash dumps from old releases
  cannot be symbolised.

## Blurt and SlickClock builds

The **command-bars** job in [Rust CI](../.github/workflows/rust-ci.yml) is the consolidated
repository's download path for these apps. It builds each on Windows, runs the shared smoke
test and stages `blurt-dev-x64` and `slickclock-dev-x64` with their license notices. A
release of ElevenClock-rs uses its own installer and update feed. [Blurt downloads](../crates/blurt/README.md#downloads-and-support),
[SlickClock downloads](../crates/slickclock/README.md#downloads-and-support)

To reproduce the job on native Windows at the same commit, use the `small` profile and
static CRT, then run the smoke test in a disposable account.

```powershell
$env:RUSTFLAGS = '-C target-feature=+crt-static'
cargo build --locked --profile small --target x86_64-pc-windows-msvc -p blurt -p slickclock
$bin = 'target/x86_64-pc-windows-msvc/small'
./scripts/test-rust-command-bar.ps1 -Blurt "$bin/blurt.exe" -SlickClock "$bin/slickclock.exe" -DisposableAccount
```

Read each executable's version from its own crate and keep the change notes under its
application in the [changelog](../CHANGELOG.md). Share the link to the successful CI run
with testers so they can identify and download the retained artifact for that commit.
For rollback, exit the running host and use the matching artifact from a previously
verified run. Back up the shared profile before testing a downgrade, including a Notes
file stored in a separate location. Both hosts use that profile.
[Shared files](../crates/slickclock/README.md#your-files)

## Identity and ownership

AppId `{97911B67-52D7-4D9B-B833-29303BC540A7}`; the original app's is
`{D62480B8-71F1-48CE-BEEC-9D3E172C87B5}`. Binaries go to
`%LOCALAPPDATA%\Programs\ElevenClock-rs`, data to `%LOCALAPPDATA%\ElevenClock-rs`, the
shortcut to the user's Start menu. The startup value is **`ElevenClockRust`**.

- Setup is per user (`PrivilegesRequired=lowest`, no elevation override), with no HKLM
  actions, reset tasks or legacy process termination. Startup stays off unless chosen in
  the app.
- Uninstall removes installed files and the shortcut, with no recursive or wildcard
  deletion; private data and unowned files stay. It removes the Run and StartupApproved
  values only when the command is the quoted installed executable plus `--startup`. Portable
  copies' values and `elevenClock` are left alone. Updates keep the opt-in at the same path.
- Setup registers the `elevenclock:` template links unless another copy or program owns
  them, and uninstall removes them only when they open the installed app.
- The launcher uses the same install folder, and the two never manage it together: setup
  refuses when `elevenclock-rs-launcher.exe` is there, the uninstaller's file list never
  includes the launcher, and the launcher refuses when the installer's uninstall entry
  exists. The one exception is [`/REPLACEOTHER`](#replacing-a-managed-or-portable-copy).

## Installing while the clock runs

What administrators see (switches, exit codes, log lines) is in
[installer deployment](installer-deployment.md#install-and-upgrade). The rules to keep:

- A running app is closed only with consent (interactive prompt, or `/CLOSEAPP` when
  silent) and **never terminated**. A managed copy is never closed, except by
  `/REPLACEOTHER`.
- Setup asks the app to exit (`WM_CLOSE`) only at Preparing to Install, so cancelling the
  wizard leaves the clock running. It then waits for the app and its discovery helper to
  release the executable, and otherwise replaces nothing. The request cannot be withdrawn:
  an app that answers later still exits.
- This also works for installed versions older than the flag. Their uninstaller does not
  know `/CLOSEAPP`.
- A clock that was closed starts again with `--startup`, also when setup fails afterwards.
  The startup registration is not touched.

## Replacing a managed or portable copy

[Switching copies](installer-deployment.md#switch-from-a-managed-or-portable-copy) describes
what `/REPLACEOTHER` does; the
[managed launcher design](design/managed-launcher.md#replacing-a-managed-copy) why it works
in that order. The rules to keep:

- A managed copy is converted only in its own folder. From it, setup removes only the
  launcher, its `.old` copy, `source.txt`, `template-links.txt` and staged or temporary
  copies with the launcher's exact naming. A portable folder is never changed or deleted.
- Startup and template links move only if the value is exactly the quoted path of the local
  launcher or of an `elevenclock-rs.exe`, with its own argument. Setup never turns startup
  on, and an entry turned off in Windows stays off.
- A switch that fails before the new files are in place leaves the old copy usable. An
  incomplete one exits with code 20, and a second run finishes it.

## Lifecycle tests and rollback

These scripts change the account: use a fresh disposable one with no overlay app running.

```powershell
./scripts/test-rust-installer.ps1 -DisposableAccount
# With an earlier setup, also the update and rollback cases:
./scripts/test-rust-installer.ps1 -DisposableAccount -PreviousInstaller C:/artifacts/earlier-setup.exe
./scripts/test-rust-managed.ps1 -DisposableAccount
./scripts/test-rust-replace.ps1 -DisposableAccount -PreviousManaged C:/artifacts/managed.zip -PreviousPortable C:/artifacts/portable.zip
```

The update case writes version 7 preferences, so its earlier setup must be 0.4.0;
`rust-release.yml` pins the published 0.4.0 files by SHA-256. A reinstall of the identical
executable is never update or rollback evidence; two different development builds can check
the mechanics, but not preference migration between releases. Hosted runners and developer
images cannot prove the clean-runtime, non-admin or real sign-in cases
([tested configurations](tested-configurations.md)).

User rollback: exit the app, uninstall in Windows Settings > Apps, install the earlier setup,
start it from Start, check its version on the Support page and choose startup again if
wanted. An older app that cannot read the preferences runs on defaults and refuses to save
([compatibility](design/preferences.md#compatibility-and-retained-fixtures)); do not edit
them by hand. Exiting alone brings back the Windows clock, which was never disabled. Start
the original ElevenClock only after this app has exited.

For a portable rollback, exit the app, unpack a verified older portable ZIP in a separate
folder and start it there. Repair any startup or template link that pointed to the other
portable folder. For a managed rollback, the deployment owner restores the matching older
files and checksum list on the share and checks a pilot account's next launcher start.
The same preferences compatibility rules apply to each distribution.
[Portable startup](user-guide.md#start-with-windows),
[managed update and rollback behavior](managed-deployment.md#how-updates-reach-users)

## Critical fixes for a supported older deployment

Branch from the exact published tag used by the deployment. Backport the smallest fix and
its regression test, give the package a new patch version and document any preference
compatibility consequences. Rehearse the patch from the exact previous package on a
disposable account, including sign-in if startup behavior is relevant. Build the approved
commit in Distribution mode and retain its source revision, checksums and test evidence.

For administrator-controlled delivery, supply the installer and its checksum to the team
that maintains the deployment, or have the owner stage the versioned managed payload on
their share. Ask that team to record the detected version, the pilot result and the rollback
version. The ordinary `v*` workflow publishes to the public update feed, so use it when the
patch is intended as the current public version.
[Installer detection](installer-deployment.md#detection), [managed rollout](managed-deployment.md#roll-out-to-users)

## WinGet submission

The manifests in `packaging/winget/manifests/t/tjorim/ElevenClock-rs/` are submission
inputs, not proof that the package is in the community catalog. Submit only the standard
installer, never the managed or portable ZIP.

1. Copy the version directory and update every version, the release and license links, the
   versioned installer URL and its SHA-256 (`winget hash` on the downloaded setup). Never use
   a latest-release URL or replace a published installer.
2. Keep `{97911B67-52D7-4D9B-B833-29303BC540A7}_is1` as ProductCode (also in
   AppsAndFeaturesEntries), and the publisher and name identical to the installer's, so that
   downloaded-setup installs are recognized.
3. For a setup that supports `/CLOSEAPP`, add it to the `Silent` and `SilentWithProgress`
   switches, or `winget upgrade` fails whenever the clock runs. Leave the 0.2.0 manifests as
   they are. The uninstall command does not include it: exit the app before a silent
   `winget uninstall`.
4. Validate on Windows:

   ```powershell
   $manifest = 'packaging/winget/manifests/t/tjorim/ElevenClock-rs/<version>'
   winget validate --manifest $manifest
   # Enabling local manifests may require an elevated terminal; installation must not.
   winget settings --enable LocalManifestFiles
   winget install --manifest $manifest --scope user
   ```

5. On a disposable standard-user Windows 11 x64 account, keep the output and logs and check:
   no UAC; upgrading an older downloaded setup with startup and custom preferences keeps both
   and updates the version (with the clock running if the manifest passes `/CLOSEAPP`);
   `winget uninstall --id tjorim.ElevenClock-rs --exact` keeps preferences and removes the
   owned Run value.
6. On another account with the managed ZIP deployed, `winget upgrade --all` does not select
   it, and a local-manifest install refuses without changing its files.
7. Submit the tested directory in a fork of
   [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs), following its
   contributing guide and
   [validation requirements](https://github.com/microsoft/winget-pkgs/blob/master/doc/Validation.md).
   An unsigned EXE may not be accepted; a matching hash does not establish acceptance. Do not
   bypass SmartScreen.
8. After acceptance, repeat install and upgrade from the community source, including
   detection of a downloaded older setup. Then add `winget install --id tjorim.ElevenClock-rs
   --exact --scope user` and the matching upgrade command to the README and the
   [user guide](user-guide.md#install). Manifest updates are manual; add no repository token
   or workflow permissions for them.

`winget` may not show why setup refused, and Inno's codes 1 and 7 do not identify one cause,
so do not map them to a WinGet `ExpectedReturnCodes` response. Rerun setup with `/LOG` and
read [the log lines](installer-deployment.md#exit-codes-and-logs) (0.2.0 logs only the
managed refusal).
