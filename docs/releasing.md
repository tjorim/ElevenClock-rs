# Packaging and releasing

Releases are unsigned GitHub releases with four assets: the installer, the portable
ZIP, the managed ZIP for company deployments and `SHA256SUMS.txt`. The source is the tagged commit, which GitHub also attaches
to every release as a source archive. What has been tested is in
[tested configurations](tested-configurations.md). The [code signing policy](../README.md#code-signing-policy) describes the planned
SignPath signing; the winget submission procedure is below. The name and channels
are in [product name](product-name.md).

## Publishing a release

1. Add a `## Version <version>` section to [What's new](whats-new.md), written for the
   people who use the app. Set `version` in the root `Cargo.toml`, and decide what
   [users hear of it](design/settings.md#whats-new-after-an-update) in
   `crates/clock-windows/src/whats_new.rs`: set `NOTES_VERSION` to this version if it has
   changes worth listing, and `HIGHLIGHT_VERSION` too if they are worth a Windows
   notification; otherwise leave them. Merge all of it to `main`. Until the release is
   published, the website shows the page only under
   [Next](../site/README.md#versions).
2. Tag the merge commit `v<version>` and push the tag:

   ```sh
   git tag v0.1.0 && git push origin v0.1.0
   ```

3. `rust-release.yml` checks that the tag matches the workspace version, builds in
   `-Mode Distribution`, runs the installer lifecycle, managed ZIP and replacement tests, then
   creates the GitHub release with the artifacts. Its notes are the section of
   [What's new](whats-new.md), made by `scripts/release-notes.py`, and the download text of
   the workflow; a version without a section stops before the build. A failed build publishes nothing; fix it, delete the
   tag and push it again.
4. When that workflow has succeeded, check the Website run that follows it. It
   [puts the new release at the main address](../site/README.md#versions) and keeps the
   previous one under its version number. If any version fails to build, the website
   stays as it was. If the release workflow fails after the release is created, start
   the Website workflow by hand on `main`.

Before tagging, install and use the exact build on a clean Windows 11 x64 account.

Call out under *For administrators* in [What's new](whats-new.md) any release that raises the preferences file version.
An older app cannot read the newer file, so rolling back (including a managed
deployment that puts an older build on the share) leaves users on defaults, unable to
save, until they return to the newer build.

Keep the release notes and the asset list short. The app's update check reads at most
64 KiB of the `releases/latest` response, which includes the full notes and one JSON
object per asset; a larger response is a silent "Couldn't check for updates" on every
installed copy ([ADR 0003](adr/0003-update-checks.md)). `v0.3.0` is about 11.5 KB.
`rust-release.yml` fails the publish job when the response for the new tag exceeds half
the cap (32 KiB). If you edit the notes by hand later, check the size yourself:

```sh
gh api repos/tjorim/ElevenClock-rs/releases/latest | wc -c
```

Release artifacts are named `ElevenClock-rs-<version>-x64-*`; development builds add
the commit and `-dev`.

## Build and artifacts

On native Windows with MSVC/SDK, stable Rust, Python 3.11+ (development only) and
[Inno Setup 6.7.3](https://jrsoftware.org/isdl.php), run from the repository root:

```powershell
cargo fetch --locked
./scripts/package-rust-release.ps1
```

The output directory must be new; choose another with `-OutputDirectory dist/name`.
Use `-Python <path>` or `-Iscc <path>` if needed. The driver builds `clock-app` and `clock-launcher` with
`--locked`, `x86_64-pc-windows-msvc`, a separate `target/packaging` directory,
and [`-C target-feature=+crt-static`](https://doc.rust-lang.org/reference/linkage.html#static-and-dynamic-c-runtimes).
No global flags or developer build defaults change. The release profile retains PDBs.

The PR/manual `rust-release.yml` workflow uploads these development artifacts:

| Artifact | Contents |
| --- | --- |
| `*-setup.exe` | Normal per-user installer, Start menu shortcut, uninstaller |
| `*-portable.zip` | One `ElevenClock-rs/` folder with the executable, `README.txt`, `LICENSE.txt`, `THIRD-PARTY-NOTICES.txt` and `RUST-COPYRIGHT.html` (an explicit allowlist) |
| `*-managed.zip` | One `ElevenClock-rs/` folder with the user `README.txt`, deployment-manager `README-MANAGER.txt`, launcher and license notices ([ADR 0004](adr/0004-managed-launcher.md)); the app is the same executable, stored as `elevenclock-rs.data` so nobody runs it from the share, with a `SHA256SUMS.txt` that lists it |
| `SHA256SUMS.txt` | Installer, portable ZIP, managed ZIP and raw executable (app and launcher) hashes |
| Separate symbols artifact | Matching PDB and its own checksums, for debugging a recent build |
| Packaging evidence (failed runs only) | Actual installer/lifecycle/Settings logs and environment limitations |

Only the installer, the portable ZIP, the managed ZIP and `SHA256SUMS.txt` are published
on a release. There is no managed installer: the launcher deploys the app without one.
`verify` checks that the app executable is byte-identical in the setup payload, the
portable ZIP and the managed ZIP, and that the launcher passes the same system-DLL and
dynamic-CRT gate with no network imports (`winhttp.dll`, `wininet.dll`, `ws2_32.dll`).
The symbols stay a workflow artifact with the default retention, so crash dumps from
older releases cannot be symbolised. Each package gets its own
readme from `packaging/` (`INSTALLER-README.txt` is the installer's `InfoBeforeFile`;
`PORTABLE-README.txt` and `MANAGED-README.txt` become the ZIPs' user `README.txt`;
`MANAGED-MANAGER-README.txt` additionally ships as `README-MANAGER.txt` in the managed ZIP).
The PE import inspection, the dynamic CRT ban and the system-DLL allowlist run at build time
(`prepare`, and again on the shipped executable in `verify`); their results are not
published.

Formatting, linting, unit tests and portable script regressions run in
`rust-ci.yml`; the packaging workflow only builds and validates the candidate.
For manual validation, run both workflows against the same ref. The packaging
build remains separate because it links the static runtime. New runs cancel
superseded packaging runs on the same ref.

The source is the tagged commit on GitHub, and `Cargo.lock` pins the exact dependency
versions. To rebuild a release, check out the tag and run:

```powershell
$env:RUSTFLAGS = '-C target-feature=+crt-static'
cargo build -p clock-app --release --target x86_64-pc-windows-msvc --locked
```

MSVC/SDK and a current stable Rust toolchain remain build prerequisites. This is not a
byte-for-byte reproducibility guarantee. Keep unrelated nonignored files out of a
packaging checkout.

`-Mode Distribution` rejects a dirty checkout and a packaging readme that
says "Distribution is blocked". Pull requests and manual runs build in Development
mode with read-only permissions; only a `v*` tag runs the `publish` job, which has
`contents: write` and no signing identity. No product prerequisite installer is run.

## Identity and ownership

New AppId: `{97911B67-52D7-4D9B-B833-29303BC540A7}`; legacy AppId:
`{D62480B8-71F1-48CE-BEEC-9D3E172C87B5}`. Install binaries under
`%LOCALAPPDATA%\Programs\ElevenClock-rs`, data under
`%LOCALAPPDATA%\ElevenClock-rs`, shortcut in the current user's Start menu.
The startup registry value is **`ElevenClockRust`**.

The install folder is shared with managed copies (ADR 0004): the launcher deploys the
app, and itself, into the same `%LOCALAPPDATA%\Programs\ElevenClock-rs`. The two never
manage it together. Setup refuses (`InitializeSetup`, and `PrepareToInstall` for a
`/DIR` folder) when `elevenclock-rs-launcher.exe` is in the folder: "A copy managed by
your organization is installed for this account." The uninstaller's file list is an
explicit allowlist that never includes the launcher or its state file. The launcher
refuses in turn when the installer's uninstall entry exists. The one exception is
[`/REPLACEOTHER`](#replacing-a-managed-or-portable-copy).

Inno uses `PrivilegesRequired=lowest` with no elevation override; packaging verifies
the executable's `asInvoker` / `uiAccess=false` manifest. Startup stays off unless
chosen in the app. Uninstall removes installed files and the shortcut, preserving
private data and unowned files; no recursive/wildcard deletion, reset tasks, HKLM
actions or legacy process termination. It removes Run and StartupApproved values
only when the Run command matches the quoted installed executable plus `--startup`
(case-insensitive, outer whitespace ignored). Other portable commands, malformed
values and legacy `elevenClock` are left alone. Updates preserve opt-in at the same
path. A running app is closed only with consent, and never terminated: see
[Installing while the clock runs](#installing-while-the-clock-runs).

## Installing while the clock runs

| Situation | Setup | Uninstall |
| --- | --- | --- |
| Interactive, clock running | Asks before closing it; No changes nothing | Same |
| Silent with `/CLOSEAPP`, clock running | Closes it, installs, starts it again | Closes it and uninstalls |
| Silent without `/CLOSEAPP`, clock running | Refuses | Refuses |
| Clock not running | Installs and does not start it | Uninstalls |

`/CLOSEAPP` matters only with `/SILENT` or `/VERYSILENT`; an interactive run always asks.
For an unattended install or update, and an unattended uninstall:

```bat
ElevenClock-rs-<version>-x64-setup.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPP /LOG="setup.log"
"%LOCALAPPDATA%\Programs\ElevenClock-rs\unins000.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPP /LOG="uninstall.log"
```

- Setup asks the app to exit (`WM_CLOSE`, the same as **Exit ElevenClock-rs**) at the
  Preparing to Install step, so cancelling the wizard before that leaves the clock running.
  This also works for installed versions that predate the flag, such as 0.4.0. Their
  uninstaller does not know `/CLOSEAPP`; update first, or exit the app.
- It then waits up to about 30 seconds for the app and its discovery helper to end and
  release the executable. If they do not, it stops without replacing files. The request
  cannot be withdrawn: an app that responds later still exits.
- The clock starts again with `--startup`, so Settings stays closed. This also happens when
  setup fails after closing it. The startup registration is not touched.
- Changes in Settings that were not applied are lost.
- A portable copy counts as the running clock. Setup starts that same copy again, not the
  installed one; the prompt shows its folder. Uninstall closes it and does not restart it.
- A managed copy is never closed, with or without the flag, except by `/REPLACEOTHER`.
- Run setup as the user, not elevated. An unelevated setup cannot close an elevated app,
  and a clock started again by an elevated setup would be elevated too.
- PowerShell's `Start-Process -Wait` also waits for child processes, so it would wait for
  the restarted clock. Use `-PassThru` and `WaitForExit()` instead.

| Setup exit code | Meaning here |
| --- | --- |
| 0 | Installed |
| 1 | Refused at the start: a managed copy is present, or the clock runs and a silent setup lacks `/CLOSEAPP` |
| 7 | Refused at Preparing to Install: the clock or a launcher did not exit in time, the clock could not be asked to, or the user chose No |
| 20 | Only with `/REPLACEOTHER`: installed, but the other copy was not replaced completely; run setup again |
| Other | See [Inno exit codes](https://jrsoftware.org/ishelp/topic_setupexitcodes.htm) |

Codes 1 and 7 can have other causes; the log tells them apart. The uninstaller returns 0
when it is done and [another value](https://jrsoftware.org/ishelp/topic_uninstexitcodes.htm)
when it refused or failed. Log lines start with:

| Log line | Meaning |
| --- | --- |
| `refused: managed copy present`, `refused: managed copy is running` | Nothing was closed or changed |
| `refused: app still running` | No `/CLOSEAPP`, the user chose No, or the app cannot be asked (elevated) |
| `closing:`, `closed:` | The app was asked to exit; it has ended |
| `timed out:` | The app, its helper or another session still uses the executable |
| `restarted:`, `restart skipped:`, `restart failed:` | What happened to the clock afterwards |

## Replacing a managed or portable copy

`/REPLACEOTHER` moves an account to the installed copy in one run, unattended or not:

```bat
ElevenClock-rs-<version>-x64-setup.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPP /REPLACEOTHER /LOG="setup.log"
```

| Situation | Without the flag | With the flag |
| --- | --- | --- |
| Managed copy present | Refuses | Converts it to an installed copy |
| Portable copy running | Installs, starts the same portable copy again | Installs, starts the installed copy |
| Startup or template links belong to a portable copy | Left alone | Moved to the installed copy |
| No other copy | Normal install | Normal install |

- The flag does not close a running clock by itself: a silent setup also needs `/CLOSEAPP`.
- A managed copy is converted only in its own folder, not together with another `/DIR`.
- From the managed copy it removes only the launcher, its `.old` copy, `source.txt`,
  `template-links.txt` and staged or temporary copies with the launcher's exact naming. A portable folder is never
  changed or deleted.
- Startup is moved only if the `ElevenClockRust` value is exactly the quoted path of the
  local launcher or of an `elevenclock-rs.exe`, plus `--startup`. Other values stay, no entry
  is created, and an entry turned off in Windows stays off. Template links follow the same rule.
- If setup fails before the new files are in place, the old copy stays usable and is started
  again if setup closed it.
- Setup waits up to about a minute for a launcher that is running. A clock started by hand
  or at sign-in while setup is working does not stay open; start it again afterwards.
- If startup or template links cannot be moved, setup keeps the launcher of a managed copy,
  so that detection does not report the switch as complete.
- With exit code 20, setup does not start the clock if the launcher is still there, because
  it would run as a managed copy, or if the app file is not the one from this setup. The
  second run does not start it either, because it is no longer running. The user starts it
  from the Start menu or by signing in.

Limits: a portable copy that is not running and has no startup entry cannot be found, and
stays usable. Shortcuts to a portable copy or to the central launcher remain. Preferences
written by a newer portable copy cannot be read by an older installed version. The
original ElevenClock is a different product and is left alone.

| Log line | Meaning |
| --- | --- |
| `startup:`, `template links:` | Moved, nothing to move, or not recognised and left alone |
| `launcher file removed:` | One known launcher file was removed |
| `other copy replaced` | The switch is complete |
| `incomplete:` | Exit code 20; what is still to do |
| `restart withheld:` | The clock was not started: the launcher is still there, or the app file is not the one from this setup |

## Runtime and licensing

The PE gate rejects non-x64/console binaries, dynamic CRT imports including CRT API
sets, unknown DLLs and delay imports requiring review. Static CRT avoids adopting
an elevated VC redistributable installer. Import inspection does not prove clean
Windows launch: COM/DirectWrite can load further system components. Test on stock
Windows 11 x64 without VC developer runtimes, Python or Qt. A missing runtime or admin
requirement found later is a release blocker. No elevated prerequisite is silently run.

[Licensing](licensing.md) documents Apache 2.0 for the independently authored Rust implementation and original
replacement icon. The packaging script copies the root Apache LICENSE into
`LICENSE.txt` for both installer and portable ZIP. The inherited Python application
and imagery, with GPLv3 and the original credits to Martí Climent and Xavier
Delugo, were removed from the tree at cutover. They are no longer in the tree
and were never installed; they remain in Git history (see the
[migration guide](migration.md#legacy-reference)). The stale upstream Apache
README sentence does not relicense that legacy material. The full dependency
inventory supplies original notices (including build/test dependencies); Rust's
COPYRIGHT.html supplies toolchain notices. Hash-checked supplemental notices retain
LF bytes on Windows.

## Lifecycle and rollback

Only in a disposable account, with neither overlay app running:

```powershell
./scripts/test-rust-installer.ps1 -DisposableAccount
# On a fresh disposable account, with a distinct earlier development/release build:
./scripts/test-rust-installer.ps1 -DisposableAccount -PreviousInstaller C:/artifacts/earlier-setup.exe
```

The harness refuses existing app/data/shortcut/startup state. It checks hashes,
default install, shortcut launch, real Settings/Support journey, reinstall, owned
startup removal, private/unowned/legacy preservation, quoted Unicode paths, portable
startup preservation, ZIP launch and quiet marker launch. With the clock running it
covers setup and uninstall with and without `/CLOSEAPP`, both prompts, an unresponsive
app, a lingering helper, a portable copy and, when the harness itself is elevated, an
elevated clock that an unelevated setup may not close. These running-clock cases are
independent: after a failure the rest still run, and the script then fails with all of
them listed. It preserves sentinel files intentionally, so use a fresh account per run. With an earlier installer it
checks update hashes, restoring/launching that earlier executable, and updating it with
`/CLOSEAPP` while it runs, with its preferences and startup; `rust-release.yml` passes the
published 0.4.0 setup, pinned by SHA-256. That update case writes version 7 preferences,
so the earlier setup must be 0.4.0. Same-version
reinstall of the identical executable is never counted as update/rollback evidence.
The managed ZIP has its own harness, also for a disposable account and run by
`rust-release.yml` on a separate runner (it shares the install folder with the
installer test): `./scripts/test-rust-managed.ps1 -DisposableAccount`. It runs the real
launcher from a temporary source folder, checks the deployed copy, the managed note and
`Managed: yes` in the diagnostics, that enabling Startup registers the local launcher,
that a changed source replaces the local copy on the next launch, that setup refuses
while the managed copy is present (also with `/CLOSEAPP`, leaving it running), and that `--uninstall` removes it.
`/REPLACEOTHER` has a third harness on its own runner. It starts from the published 0.4.0
managed and portable ZIPs, pinned by SHA-256 in the workflow:

```powershell
./scripts/test-rust-replace.ps1 -DisposableAccount -PreviousManaged C:/artifacts/managed.zip -PreviousPortable C:/artifacts/portable.zip
```

It covers startup on, off and disabled in Windows with the clock running and not running,
the refusals, unrecognised and write-protected registrations, a failed, an interrupted and an incomplete switch
with a rerun, launchers that run during setup, and uninstalling afterwards.
Two distinct development builds can verify replacement/rollback mechanics even
before a supported release exists; record their hashes and distinguish this from
cross-version preference migration. Hosted results
record administrator membership and elevation; developer images cannot prove the
clean-runtime, non-admin or actual Windows-logon cases.

User rollback: Exit through Settings/tray, uninstall in Windows Settings > Apps,
install the saved earlier supported installer and launch from Start. Check its
Support version; choose startup again in Settings if wanted. Private data remains;
if the older version cannot read it, it runs on defaults and refuses to save until the
newer version returns ([Downgrade safety](design/preferences.md#compatibility-and-retained-fixtures)).
Do not edit the preferences by hand. Verify Exit reveals the Windows clock. Development-build
A → B → uninstall → A mechanics passed on a standard Windows 11 account; this
does not establish cross-version release compatibility. See
[tested configurations](tested-configurations.md) for the validation scope. Returning
to the native clock immediately requires only Exit/uninstall: the underlying clock
was never disabled. Start legacy ElevenClock only after the Rust app has exited.

## WinGet submission

The candidate manifests in `packaging/winget/manifests/t/tjorim/ElevenClock-rs/0.2.0`
refer to the published 0.2.0 standard installer. Its downloaded SHA-256 was checked
against the release's `SHA256SUMS.txt`. These files are submission inputs, not evidence
that the package is available in the community catalog. Do not publish the managed
or portable ZIP under this identifier.

For each release, copy the version directory, update all package/display versions,
release and license links, the versioned installer URL and its SHA-256 (download the
setup and use `winget hash`). Never use a latest-release URL or replace a published
installer. Keep the Inno uninstall key `{97911B67-52D7-4D9B-B833-29303BC540A7}_is1`
as both ProductCode and AppsAndFeaturesEntries ProductCode, and the publisher/name
identical to the installer. This is how downloaded-setup installs are recognised.

From the first release whose setup supports `/CLOSEAPP`, add it to both the `Silent` and
`SilentWithProgress` switches. Without it `winget upgrade` fails whenever the clock runs,
which is most of the time; with it the clock is closed and started again. The user asked
for the upgrade, and only unapplied Settings changes are lost. The 0.2.0 manifests stay as
they are: that setup ignores the flag. WinGet uninstalls with the registered uninstall
command, which does not include the flag, so exit the app before a silent `winget uninstall`.

On Windows, validate before submitting:

```powershell
$manifest = 'packaging/winget/manifests/t/tjorim/ElevenClock-rs/0.2.0'
winget validate --manifest $manifest
# Enabling local manifests may require an elevated terminal; installation must not.
winget settings --enable LocalManifestFiles
winget install --manifest $manifest --scope user
```

Use a disposable standard-user Windows 11 x64 account and retain the terminal output
and installer logs. Verify no UAC. Upgrade with the clock running if the manifest passes
`/CLOSEAPP`, otherwise exit the app first; exit it before uninstalling.
Install an older downloaded setup, enable startup and save custom preferences, then
use the candidate local manifest to upgrade; check the executable version, startup
and preferences. Uninstall with `winget uninstall --id tjorim.ElevenClock-rs --exact`;
verify preferences remain and the owned Run value is removed, as with normal setup.
In a separate account deploy the managed ZIP: check that `winget upgrade --all`
does not select it and local-manifest installation refuses without changing its files.
After catalog acceptance repeat install and upgrade through the community source,
including detection of a downloaded older setup.

Setup's `/SUPPRESSMSGBOXES` hides the explanatory refusal dialogs. Do not rely on
winget displaying the reason: capture the client output on Windows. Inno reports a
failed initialization (code 1), or a Preparing to Install refusal (code 7); neither
uniquely identifies a managed copy or a running app. For diagnosis rerun setup with
`/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /LOG="setup.log"` and look for the
[log lines above](#installing-while-the-clock-runs); 0.2.0 logs only the managed refusal.
For a running app, exit via Settings or the tray and retry;
for a managed copy, use the organization's launcher instead. Do not map these shared
Inno codes to a specific WinGet ExpectedReturnCodes response.
See [Inno exit codes](https://jrsoftware.org/ishelp/topic_setupexitcodes.htm).

Copy the tested version directory into the same `manifests/t/tjorim/ElevenClock-rs/`
path in a fork of [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs),
and submit a PR following its contributing guide. Retain its validation results and
resolve failures before calling the package available. The unsigned EXE still needs
URL/SmartScreen reputation, malware scanning and unattended installation validation;
a hash match does not establish acceptance. See the upstream
[validation requirements](https://github.com/microsoft/winget-pkgs/blob/master/doc/Validation.md).
Do not bypass SmartScreen or promise acceptance of unsigned installers.

After acceptance, add `winget install --id tjorim.ElevenClock-rs --exact --scope user`
to the install steps in the README and the [user guide](user-guide.md#install), with `winget upgrade --id tjorim.ElevenClock-rs --exact`
and, if the manifest lacks `/CLOSEAPP`, the instruction to exit the app first. Until then the downloaded setup is the
supported install route. Manifest updates are manual; no repository token or release
workflow permissions are added for this channel.
