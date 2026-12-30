ElevenClock-rs (managed deployment: manager guide)

For the people managing deployment and reporting for an organization. "Manager"
means that organizational role, not a Windows administrator account. Running the
launcher or summary tool requires no elevation or UAC, only access to the relevant
files. Ask the file-server owner to provision share/NTFS permissions when needed.
For everyday use, customization, startup and support, see README.txt.

A customizable clock for the Windows 11 taskbar (stock Windows 11 x64). The
executables are not code-signed, so Windows may warn about the download.

What this package is
  The same app as the installer and the portable ZIP, plus
  elevenclock-rs-launcher.exe. The app is stored as elevenclock-rs.data so that
  nobody starts it from the share by accident; the launcher copies it to the user's
  machine as elevenclock-rs.exe. Put the ElevenClock-rs folder on a central location,
  such as a file share. Users start elevenclock-rs-launcher.exe from there (for
  example through a shortcut). The launcher copies the app to the user's own
  %LOCALAPPDATA%\Programs\ElevenClock-rs, starts that local copy and exits. The app
  never runs from the share. SHA256SUMS.txt lists the hashes of the app and the
  launcher; a file that does not match its line is not installed, so replace all three
  files together.

Updating
  Replace the files in the central folder. Each user's copy is refreshed the next
  time they start the launcher or sign in, never while the app is running. The
  central copy always wins, so putting an older build there rolls users back.
  The app has no update settings in this mode and never checks for updates itself.

Startup
  Startup is off by default and stays the user's choice in Settings > Startup.
  When it is on, Windows starts the local launcher at sign-in, so that the copy is
  refreshed first. Turning it off in Settings removes the entry.

Do not mix with the installer
  The installer and the launcher use the same local folder. Setup refuses to run
  while a managed copy is present, and the launcher refuses to run while the
  installer's copy is present. Remove one before using the other.
  Setup started with /REPLACEOTHER replaces a managed copy instead.
  The launcher registers elevenclock:// template links for each user once. A user
  can turn them off in Settings > Templates, and they stay off.
  To remove a managed copy, run elevenclock-rs-launcher.exe --uninstall from the
  central folder. It deletes only the managed files and the startup entry.
  It also removes a template URL handler if that registration still belongs to
  the local app. Local named presets, calendar themes,
  preferences and inventory are retained.

Where data lives
  Preferences and logs are in %LOCALAPPDATA%\ElevenClock-rs. The launcher writes
  launcher.log there too. Use Settings > Support > Copy diagnostics when reporting a
  problem; the report says whether the copy is managed.

Licenses
  LICENSE.txt contains Apache License 2.0 for the Rust implementation and the
  application artwork. THIRD-PARTY-NOTICES.txt and RUST-COPYRIGHT.html retain
  dependency/toolchain notices. The source is the tagged commit at
  https://github.com/tjorim/ElevenClock-rs.

Optional local inventory (managed launcher only):
Deployment managers can place elevenclock-rs-launcher.json beside the central app:
  {"schema_version":1,"local_inventory_enabled":true}
Keep it writable only by deployment managers and readable by users. No local
admin/device-management rights are needed. Missing, invalid or unreachable config
means no collection; no enabled flag is cached for offline use. Set false or remove
the file to stop future collection. The helper records identity/version/outcomes in
%LOCALAPPDATA%\ElevenClock-rs\inventory\latest.json.
Optional "report_directory" in the same JSON specifies an absolute UNC/drive path
for central publication, e.g. "\\\\fileserver\\apps\\ElevenClock-reports".
Make that root a create-only drop box: users may create and rewrite their own file
but not list, read or delete (set-up steps and a check are below).
Users must retain read-only access to the executables/configuration. Publication
needs suitable SMB and NTFS rights; the launcher creates no folders and changes no ACLs.
Reports use <report_directory>\<SID>.<installation-ID>.json. The summary command
trusts a report only if its file owner is the SID inside it. Local snapshots are
saved first; central failure never prevents startup. A bounded helper owns all I/O
and has about fifteen seconds, including publication. If a launch saved a local
snapshot but could not finish publication, the next launch republishes it when the
central configuration is readable again.
Omit report_directory for local-only inventory. Managers own central retention/cleanup.
Existing snapshots remain after disabling inventory or uninstalling the managed app.
Explain collection to users before enabling it. README.txt describes the possible
data collection; tell users which options your organization enables, where reports
are stored, who can read them and how long they are retained. See the full guide:
  https://tjorim.github.io/ElevenClock-rs/docs/managed-deployment/

Set up the drop-box folder (once, as a file-server administrator):
Use a new folder that is NOT below the read-only deployed executables; permissions
inherited from there would let every user read the reports.
 1. Share permissions: allow Change for Authenticated Users and Full Control for
    Administrators. NTFS cannot grant more than the share, so a read-only share breaks
    publishing.
 2. Folder Properties > Security > Advanced: Disable inheritance, then "Convert
    inherited permissions into explicit permissions". Remove every entry except SYSTEM
    and Administrators (Full control, this folder, subfolders and files).
 3. Add: principal Authenticated Users, Allow, applies to "This folder only", tick only
    "Create files / write data".
 4. Add: principal CREATOR OWNER, Allow, applies to "Files only", tick only: Create
    files / write data, Create folders / append data, Write attributes, Write extended
    attributes, Read attributes, Read permissions. Do NOT tick Read data, Delete, Delete
    subfolders and files, Change permissions or Take ownership. "Read attributes" is
    required: without it a user can create a file once but cannot rewrite it.
The same with commands (run once as administrator):
  icacls "\\fileserver\apps\ElevenClock-reports" /inheritance:r
  icacls "\\fileserver\apps\ElevenClock-reports" /grant "*S-1-5-32-544:(OI)(CI)F" "*S-1-5-18:(OI)(CI)F"
  icacls "\\fileserver\apps\ElevenClock-reports" /grant "*S-1-5-11:(WD)"
  icacls "\\fileserver\apps\ElevenClock-reports" /grant "*S-1-3-0:(OI)(IO)(WD,AD,WA,WEA,RA,RC,S)"
The Security tab must then list exactly: SYSTEM, Administrators, Authenticated Users
(this folder only, create files) and CREATOR OWNER (files only). If Users, Everyone or
Authenticated Users show Read or List rights, the folder is not blind.

Check it before enabling publication. Use two ordinary test accounts A and B on a PC
that can reach the share (not administrators; they can read everything by design).
Use your own path and any file name:
  As A: Set-Content "\\fileserver\apps\ElevenClock-reports\test.json" '{"a":1}'   works
  As A: the same again with shorter text                                          works
  As A: dir "\\fileserver\apps\ElevenClock-reports"                               denied
  As A: Get-Content on test.json                                                  denied
  As A: Remove-Item or Rename-Item on test.json                                   denied
  As B: Set-Content on the same test.json                                         denied
  As B: Get-Content, Remove-Item or Rename-Item on test.json                      denied
  As B: Set-Content to a new name such as b.json                                  works
  As an administrator: open the folder in Explorer                                both files visible
Delete the test files afterwards. If every line matches, set report_directory and launch
the managed app as a test user; an administrator then finds
<SID>.<installation-ID>.json in the folder. If publishing fails for a real user, check
the share's Change permission and the Read attributes tick first. Verified so far with
two local accounts over loopback SMB on Windows 11; a domain share is not yet verified.

Reports from users who run the launcher elevated are owned by the Administrators
group and show up as "unverified owner" in the summary. Anyone who can create files here
can create many; the summary ignores names that are not reports, but watch the folder's
file count and delete files whose owner does not match their name. Update progress in
the summary is each installation's local version as a share of all reports, relative to
the newest version seen (the central release version is not collected).

Optional format popularity inventory:
Add "include_clock_format":true to the same central configuration to report saved
clock format source, including user-provided literal text. Default is false. This
reads committed preferences only; it never exports other settings or writes them.
Missing/unavailable format values appear as null. Reports stay in the configured
local/central locations, with no vendor telemetry. Aggregation counts distinct users
and installations per format (including recent counts), rather than launcher runs.

Support reporting is included whenever managed inventory is enabled. Snapshots
contain bounded support_issues with fixed error/warning/info codes for launcher
failures, fallback, fact/preference lookup problems and publication status. No raw
log lines or exception text are exported. A central publication failure can only be
recorded locally while the central report remains stale; inspect last-seen times.
This reports the latest launcher observation, not live clock health or error history.

The executing local launcher can report failed/skipped refreshes, including an
already-running app, while the central configuration remains readable. A launcher
started from a share/staging folder requires a verified local launcher before it
can report. While the app is running, that check compares the local launcher with
the file that was started. Unreadable configuration still disables collection. Use
local launcher logs and last-seen timestamps for failures that cannot report. The
summary counts latest reports with source_unreachable or publication_failed.
Matching files do not negotiate helper protocol support; deploy compatible
app/launcher files together from the managed release.

Manager summary (no app launch or new collection):
  elevenclock-rs-launcher.exe --inventory-summary <report-root> <output.json> [recent-days] [--skip-owner-check]
Use Start-Process -Wait -PassThru in PowerShell to wait and inspect ExitCode. Default
recent window is 30 days. Output's existing parent must be outside the report tree.
--skip-owner-check accepts reports from any file owner; use it only for local snapshots you
copied in yourself, never for a drop-box folder.
The JSON includes distinct users/installations, recent counts, a version breakdown with
update percentages (relative to the newest version seen, not the central release), format adoption,
support issues, source-unreachable and publication-failure counts, and latest snapshots. Protect it like the source identity-bearing
reports. Invalid/future reports are excluded and counted; unreadable inputs fail
without replacing a previous summary. Exit codes: 0 success, 1 I/O/limit failure,
2 invalid arguments. No console output, dashboard or scheduled job is installed.
