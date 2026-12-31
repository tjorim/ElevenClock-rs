# ElevenClock-rs

![ElevenClock-rs icon](assets/icon.png)

A customizable clock for the Windows 11 taskbar ([website](https://tjorim.github.io/ElevenClock-rs/)). It shows your own
date and time format, such as the ISO week date `2642.2` (2026, week 42, Tuesday), in place
of the taskbar clock on one or every display. It can show a second time zone beside your
own. The Windows clock is never changed or disabled; it sits underneath, so exiting always
brings it straight back.

- **Light.** About 3 MiB of memory and around 0.01% CPU while running
  ([measured](https://tjorim.github.io/ElevenClock-rs/docs/tested-configurations/#resource-use)). There is no busy loop: the
  clock updates only when its text changes, plus a cheap taskbar check every 2 seconds.
- **Self-contained.** One native executable: no Python, Qt or Visual C++ runtime to
  install.
- **Stays out of the way.** Installs for your account without administrator rights,
  starts at sign-in only if you turn that on, and goes online only to check for updates
  when you ask it to or opt in.

![The ElevenClock calendar, with ISO week numbers, open above the clock on the taskbar](docs/design/images/taskbar/calendar.png)

![The Settings window on the Clock page, with a preview of the clock above the format and look settings](docs/design/images/settings/clock.png)

## Download

Get `ElevenClock-rs-…-x64-setup.exe` from the
[latest release](https://github.com/tjorim/ElevenClock-rs/releases/latest) and run it. You
need Windows 11 on an x64 PC, and no administrator rights. The release also has a portable
ZIP and a managed ZIP for organizations.

### Other apps in this repository

- [Blurt](crates/blurt/README.md) runs a floating command bar, calculator and Notes on Windows.
- [SlickClock](crates/slickclock/README.md) combines the taskbar clock and calendar with Blurt.

Each app’s README links to its Windows development builds. The installer, ZIPs and update
feed above are for ElevenClock-rs only.

## Documentation

- **Using the app:** the [user guide](https://tjorim.github.io/ElevenClock-rs/docs/user-guide/), from installing to
  uninstalling. Coming from the original ElevenClock?
  [Moving from ElevenClock](https://tjorim.github.io/ElevenClock-rs/docs/migration/).
- **For administrators:** [choosing a package](https://tjorim.github.io/ElevenClock-rs/docs/choosing-a-package/), then
  [installer deployment](https://tjorim.github.io/ElevenClock-rs/docs/installer-deployment/) or
  [managed deployment](https://tjorim.github.io/ElevenClock-rs/docs/managed-deployment/).
- **For developers:** the [developer documentation](docs/developers.md).

See the [changelog](CHANGELOG.md) and [roadmap](PLAN.md) for all three applications.

## Contributing

Bug reports and pull requests are welcome; start with [contributing](CONTRIBUTING.md).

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

**ElevenClock-rs privacy policy:** The standalone clock makes no network requests except when you click **Check now**
on the Support page in Settings or turn on **Check for updates automatically** on the
General page (off by default). These checks contact GitHub Releases with your IP address
and app version ([privacy](docs/privacy.md)). The check connects directly and does not use
a system proxy, so behind a proxy it reports “Couldn't check for updates.” (the **GitHub
Releases** button still works in your browser). Managed copies never check GitHub, and an
administrator can turn the checks off for every user of a PC with a [machine
policy](docs/privacy.md#machine-policy). There is no telemetry, upload or crash reporter;
Copy diagnostics only copies local text to your clipboard.

## License

The Rust implementation, its tooling and the [application artwork](assets/README.md)
are licensed under [Apache License 2.0](LICENSE). Copyright 2026 ElevenClock-rs
contributors. Third-party dependencies keep their own licenses; see
[dependencies](docs/dependencies.md).

The [original Python app](docs/migration.md#legacy-reference) remains under GPLv3.
ElevenClock-rs releases exclude it. [Licensing](docs/licensing.md) documents the Apache 2.0
decision, and [product name](docs/product-name.md) records the name and distribution
channels.
