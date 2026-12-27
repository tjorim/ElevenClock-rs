# ElevenClock-rs

![ElevenClock-rs icon](assets/icon.png)

A customizable clock for the Windows 11 taskbar ([website and documentation](https://tjorim.github.io/ElevenClock-rs/)). It shows your own date and time
format, such as the ISO week date `2642.2` (2026, week 42, Tuesday), in place of the
taskbar clock on one or every display. The Windows clock is never changed or
disabled; it sits underneath, so exiting always brings it straight back.

- **Light.** About 3 MiB of memory and around 0.01% CPU while running
  ([measured](https://tjorim.github.io/ElevenClock-rs/docs/tested-configurations/#resource-use)). There is no busy
  loop: the clock updates only when its text changes, plus a cheap taskbar check
  every 2 seconds.
- **Self-contained.** One native executable: no Python, Qt or Visual C++ runtime to
  install.
- **Stays out of the way.** Installs for your account without administrator rights,
  starts at sign-in only if you turn that on, and goes online only to check for
  updates when you ask it to or opt in.

## Install

You need stock Windows 11 on an x64 PC. No administrator rights are needed.

1. Download `ElevenClock-rs-…-x64-setup.exe` from the
   [latest release](https://github.com/tjorim/ElevenClock-rs/releases/latest).
   Windows may warn that the download is not code-signed.
2. Run it. It installs for your account only.
3. Open **ElevenClock-rs** from the Start menu.

If you used the original ElevenClock, quit it and switch it off in
**Windows Settings > Apps > Startup** first. The [migration guide](https://tjorim.github.io/ElevenClock-rs/docs/migration/)
explains this and what changed.

The release also has a portable ZIP: extract it to a folder you can write to and
double-click `ElevenClock-rs\elevenclock-rs.exe`. Use that ZIP when a browser or
policy blocks the installer download.

Companies that deploy from a central location use the managed ZIP. It holds the same app
and a launcher that keeps each user's local copy up to date. It includes a user
`README.txt` and a deployment-manager `README-MANAGER.txt`; managing the deployment
does not mean using a Windows administrator account. The
[managed deployment guide](https://tjorim.github.io/ElevenClock-rs/docs/managed-deployment/)
covers setup. Do not combine it with the installer on one account.

IT teams that package the installer with Intune, Configuration Manager or a similar tool
find the silent commands, detection and exit codes in the
[installer deployment guide](https://tjorim.github.io/ElevenClock-rs/docs/installer-deployment/).

## Use

The first launch opens **Settings**. Closing Settings keeps the clock running. After an
update with something new, Settings and the clock's menu offer **What's new** until you
have seen it; it opens in your browser.

| Settings page | What you can change |
| --- | --- |
| Date and time | Pick a preset or write your own format, with a live preview and a list of every supported token. Presets: *ISO week date* (`2642.2`), *Calendar year + ISO week*, *Time + ISO week date* (two lines) |
| Appearance | Primary display only or all displays; font family, size 6–24 pt, bold, italic and alignment; theme System, Light, Dark or Match taskbar; a custom text color and background color |
| Interaction | What a left click on the clock does: the Windows calendar (default), the ElevenClock calendar with ISO week numbers, or a program or document; a [theme](docs/calendar-themes.md), spacing, view and parts for the ElevenClock calendar |
| Position | The clock on the left of the taskbar, a second clock at the other end, the top or bottom of the screen, pinned to the desktop, extra width and offsets, and covering the Windows clock or the notification area |
| Startup | Start ElevenClock-rs when you sign in. Off until you turn it on |
| Support | Status, **Copy diagnostics**, the app version, **What's new** and update checks |
| Templates | Review shared format-and-appearance links, copy your own template link, save/load/delete local presets, and enable `elevenclock://` links for your Windows account |

Click **Apply** or **OK** to use your changes; **Cancel** discards them, and
**Reset to defaults** stages the defaults for you to apply. A format that is invalid
or does not fit the taskbar is explained beside the field and is never applied.

[Design your clock](https://tjorim.github.io/ElevenClock-rs/design/) on the website
previews the clock and the ElevenClock calendar. Build a format with draggable pieces or
keyboard controls, try the calendar's views and spacing, make your own colors and copy a
share link. Open a compatible link in the app, select **Review template**, then
**Apply** when it looks right. The installer and the managed version register these
links; in the portable version, **Website editor** offers to turn them on. Templates
include format text, font size and theme; startup and organization settings stay local. See [templates and sharing](docs/design/templates.md)
for registration, privacy and local preset details.

On the taskbar:

- **Left-click** the clock to open the Windows calendar and notifications. In
  **Settings > Interaction** you can choose the ElevenClock calendar, which shows
  ISO week numbers, instead; a left click then no longer opens Windows notifications,
  so press **Win+N** for those.
- The ElevenClock calendar shows the selected day in your clock format, so you can
  look up that 13 October 2026 is `2642.2`. **Copy** or **Ctrl+C** puts it on the
  clipboard; selecting a day copies nothing. Lines of your format that show a time are
  left out, and if no date is left, you get the ISO week date.
- The ElevenClock calendar has built-in and [custom themes](docs/calendar-themes.md).
  It shows one month, or where the display has room ten weeks in a tall window (as
  continuous weeks or as months stacked) or the previous and next month beside it. The
  mouse wheel changes the month. Its spacing can be compact, comfortable or large, with
  larger text. The week numbers, the **Today** button and the selected day with **Copy**
  can each be hidden; without week numbers the window is narrower, and **T** and
  **Ctrl+C** keep working.
- **Right-click** the clock or the tray icon for **Settings**, **Pause clock
  replacement** (shows the Windows clock until you resume) and **Exit**.
- Starting ElevenClock-rs again from the Start menu opens Settings for the clock that
  is already running.

## Getting help

Open **Settings > Support** and click **Copy diagnostics**, then paste the text into
a [new issue](https://github.com/tjorim/ElevenClock-rs/issues/new). The report
contains no user name, file paths or window titles, and nothing is sent anywhere
unless you paste it yourself.

## Uninstall and rollback

1. Choose **Exit ElevenClock-rs** in Settings or the tray menu. The Windows clock
   shows again.
2. Uninstall from **Windows Settings > Apps > Installed apps**. The uninstaller
   also removes ElevenClock-rs from startup. Your ElevenClock-rs settings are kept,
   so reinstalling restores them.

To go back to an earlier version, uninstall and run the earlier installer; to go back
to the original ElevenClock, see [Going back](https://tjorim.github.io/ElevenClock-rs/docs/migration/#going-back).

## Not supported

Windows 10, ARM64 devices, Windows Insider builds, and taskbar replacements such as
ExplorerPatcher or StartAllBack. Taskbars on the side or top of the screen are
handled but [not yet checked on Windows](https://tjorim.github.io/ElevenClock-rs/docs/tested-configurations/#not-checked-or-known-limitations).
Internet time sync, notification counters, custom gestures, format expressions and
time offsets, extra time zones, translations and settings import from the original
ElevenClock are not available; the [migration guide](https://tjorim.github.io/ElevenClock-rs/docs/migration/#what-carries-over-and-what-does-not)
lists everything that was removed.

## Contributing

Build, test and packaging instructions are in the
[contributor guide](https://tjorim.github.io/ElevenClock-rs/docs/contributing/) and the [release guide](https://tjorim.github.io/ElevenClock-rs/docs/releasing/).
The [docs index](https://tjorim.github.io/ElevenClock-rs/docs/) maps the design records and Windows evidence.

## Contributors

Thanks to everyone who has contributed to ElevenClock-rs, including:

- [@flyingjackal456](https://github.com/flyingjackal456) — font styling, click action, Match taskbar, notification cover, multi-monitor discovery fix, and memory diagnostics docs

See the [GitHub contributors list](https://github.com/tjorim/ElevenClock-rs/graphs/contributors) for the full history.

## Name

ElevenClock-rs is a Rust rewrite of [ElevenClock](https://github.com/marticliment/ElevenClock)
for Windows 11, begun as a fork of it; the `-rs` suffix is the usual marker for a Rust
port. It is an independent project maintained by tjorim; affiliation with or
endorsement by the original ElevenClock project is not claimed.

Thanks to Martí Climent and the ElevenClock contributors for the original app, which
inspired this one.

## AI assistance

ElevenClock-rs is developed with help from AI coding agents. They write and revise
much of the code, tests and documentation under the maintainer's direction; the
maintainer reviews and merges every change. The same CI checks and Windows testing
apply whoever wrote the change.

## Code signing policy

Releases are currently unsigned. Once approved, Windows releases will use free code
signing provided by [SignPath.io](https://about.signpath.io/), certificate by
[SignPath Foundation](https://signpath.org/). Every signed build comes from this
repository's GitHub Actions workflow, and each release is approved by hand.

- Committers and reviewers: [tjorim](https://github.com/tjorim)
- Approvers: [tjorim](https://github.com/tjorim)

**Privacy policy:** The app makes no network requests except when you click
**Check now** on the Support tab in Settings or enable **Check for updates
automatically** (off by default). These checks contact GitHub Releases with your IP address and
app version ([details and GitHub retention](docs/adr/0003-update-checks.md)). The check
connects directly and does not use a system proxy, so behind a proxy it reports
“Couldn't check for updates.” (the **GitHub Releases** button still works in your browser).
Managed copies never check GitHub, and an administrator can turn the checks off for every
user of a PC with a [machine policy](docs/adr/0003-update-checks.md#machine-policy). There is no telemetry, upload or crash reporter;
Copy diagnostics only copies local text to your clipboard.

## License

The Rust implementation, its tooling and the [application artwork](assets/README.md)
are licensed under [Apache License 2.0](LICENSE). Copyright 2026 ElevenClock-rs
contributors. Third-party dependencies keep their own licenses; see
[dependencies](https://tjorim.github.io/ElevenClock-rs/docs/dependencies/).

The original Python ElevenClock is GPLv3. It is no longer in this tree and is not
part of ElevenClock-rs releases; the [migration guide](https://tjorim.github.io/ElevenClock-rs/docs/migration/#legacy-reference)
links the commits that contain it. [Licensing](https://tjorim.github.io/ElevenClock-rs/docs/licensing/) documents the Apache 2.0 decision, and
[product name](https://tjorim.github.io/ElevenClock-rs/docs/product-name/) records the name and distribution channels.
