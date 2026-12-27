# Native Settings and the preference flow

## What the user gets

One window, seven pages (a tab strip; `Ctrl+Tab`, `Ctrl+Shift+Tab` and
`Ctrl+PageUp/PageDown` also switch pages):

| Page | Contents |
| --- | --- |
| Date and time | Preset list (from `clock_core::format::PRESETS`, plus *Custom format*), multi-line format editor, live preview, token help |
| Appearance | Primary display only / All displays, font size 6–24 pt with spin buttons, font family pulldown listing the installed families (typeable; blank uses the system font; a family that is not installed is reported and blocks Apply), clock theme System / Light / Dark / Match taskbar (samples the composited taskbar colour), Bold / Italic checkboxes, text alignment Left / Center / Right (within the clock's own area), custom text colour and custom [background colour](#custom-background-colour), each a checkbox and a button for the standard Windows colour dialog (both ignored under a high-contrast theme) |
| Interaction | The left-click action: open the Windows calendar (default), the [ElevenClock calendar](interaction.md#elevenclock-calendar) (the page notes that a left click then no longer opens Windows notifications, and Win+N does) or a program/document at a path (text field + Browse; an empty or structurally invalid path blocks Apply). With the ElevenClock calendar, a [theme](../calendar-themes.md) list, **Open themes folder**, a line naming a problem or contrast warning, which does not block Apply, and the [layout](interaction.md#layout): a spacing list (Compact, Comfortable, Large), a [view](interaction.md#views) list (One month, Continuous weeks, Months stacked, Months side by side) and checkboxes to show the week numbers, the Today button and the selected day and Copy |
| Startup | The opt-in login-startup checkbox ([details](startup.md)); it is the Windows registration itself, not a stored preference, so nothing can drift from the OS-owned state. |
| Support | Status, Refresh status and Copy diagnostics ([details](diagnostics.md)), then the app version, [What's new](#whats-new-after-an-update) and the [update controls](#version-and-update-checks) |
| Templates | Review a shared link, share the current presentation, save/load/delete named local presets, open the website editor and enable/disable per-user template links ([details](templates.md)) |
| Position | Where the clock goes ([details](#position-page)) |

### Custom background colour

Off by default. It replaces the theme's background, including *Match taskbar*. Without
a custom text colour the text is black or white, whichever has more contrast with it. A
chosen text colour is kept; if the two chosen colours are hard to read together (a
contrast below 4.5 to 1), the page says so below them, without blocking Apply.

| Where | Color |
| --- | --- |
| The clock, a second clock, and a clock off the taskbar | The custom background |
| A covered notification area that is part of the clock's window | The custom background |
| The cover over the Windows clock, or over the notification area alone, when the clock is elsewhere | As before: it blends into the taskbar |

The 1px taskbar line that *Match taskbar* reproduces is not drawn over a custom
background. *Match taskbar* then samples the taskbar only where such a cover needs it.

### Position page

| Setting | Effect |
| --- | --- |
| Show the clock on the left of the taskbar | Places the visible clock at the left edge (the top end of a side taskbar). Disabled while a second clock is on, which already uses both ends |
| Show a second clock at the other end of the taskbar | One clock stays in the Windows clock's place and another appears at the far end. It is left out when the taskbar has no room for it |
| Cover the Windows clock | Off by default. Applies, and is enabled, only when the custom clock is not in the Windows clock's place: on the left, at the other edge of the screen or moved by a vertical offset. The original clock stays visible unless it is turned on. If a left placement cannot sit off the Windows clock while covering is off, covering stays off and the custom clock uses the remaining taskbar space |
| Cover the notification area | Grows the overlay across the tray buttons; a click in the covered strip opens the notification center, and Show Desktop stays visible and clickable |
| Extra width, Offset | Extra width 0–200 px (96-DPI units, scaled by the taskbar DPI) widens the visible clock; the offset −200–200 px shifts it sideways, or along a side taskbar. Invalid values block Apply |
| Clock location | On the taskbar (default), top of the screen or bottom of the screen. Choosing the edge that already holds the taskbar is the same as the taskbar |
| Vertical offset | −200–200 px, scaled like the offset. On a horizontal taskbar a non-zero value moves the clock off the taskbar's row; with a side taskbar it moves the clock along the bar. An invalid value blocks Apply |
| Pin the clock to the desktop when it is off the taskbar | Keeps a clock that does not overlap the taskbar behind other windows. It has no effect on a clock that is on the taskbar |

A clock never covers Show Desktop, and a clock moved off the taskbar stays on its own
display.

Below every page are the status line and the buttons that apply to the whole window:
**Exit ElevenClock-rs**, **Reset to defaults**, **OK**, **Cancel** and **Apply**.

The window uses the Windows 11 text font (Segoe UI Variable) and the Mica material
behind its title bar, through the documented `DWMWA_SYSTEMBACKDROP_TYPE`. The client
area keeps standard themed controls, so it follows high contrast and screen readers
unchanged; Windows builds without Mica simply show the plain title bar.

![First launch](images/settings/first-run.png)

### Flow

| Action | Result |
| --- | --- |
| Edit anything | Draft only. Messages and the preview update as you type; nothing is live or saved. **Apply** enables once the draft differs from what is live |
| **Apply** | Validate, check fit, **save**, and only then tell the running clock (`Input::Preferences`). The clock changes without a restart; the window stays open and says "Settings applied." |
| **OK** | Apply, then close. With no changes it simply closes |
| **Cancel**, Esc, the close button, `Alt+C` | Discard the draft and close. The clock keeps running |
| **Reset to defaults** | Stage the defaults in the controls. Nothing is saved until Apply; Cancel drops them |
| Save fails | "Settings were not saved. … Your previous settings are preserved." The live clock is unchanged, the draft stays editable, the window stays open and Apply can simply be retried ([capture](images/settings/save-failed.png)) |
| Invalid draft | Apply refuses, says so, moves the keyboard to the first problem and selects the offending token ([capture](images/settings/invalid-format.png)) |
| Damaged saved data | A notice at the bottom; defaults are shown. Apply asks for confirmation, keeps a copy of the damaged data, then saves ([notice](images/settings/damaged-notice.png), [confirmation](images/settings/recover-damaged.png)). Declining changes nothing |
| Saved data from a newer version | Everything is disabled and the notice says saving is turned off; the data is never overwritten |
| First launch | Welcome text; first-run completion is stored internally when the window is dismissed. Later launches show the normal text. A login-style start never opens Settings |
| Launch while running / tray or clock menu **Settings** | The running instance shows or focuses the one window. An already-open window keeps its unsaved edits |
| **Exit** | Explicit: removes the overlay, tray icon and helper. Closing never exits |

## Version and update checks

At the bottom of the Support page, Settings shows the running app version, taken from the same
Cargo workspace version as the executable's file properties. **GitHub Releases** opens
[GitHub Releases](https://github.com/tjorim/ElevenClock-rs/releases/latest) in your
default browser. **Check now** makes one bounded GitHub request on a worker, only
when clicked. The disabled button shows “Checking…” while Settings remains usable.
The status says “You have the latest version.”, “Version X.Y.Z is available”, or
“Couldn't check for updates.” (also the result behind a proxy: the check connects directly
and ignores the system proxy; see [ADR 0003](../adr/0003-update-checks.md)). An available result makes GitHub Releases open that release's
validated page, and explains updating: run the new setup, or exit and replace the
portable exe. Nothing is downloaded or installed.

**Check for updates automatically** starts unchecked for new installs and upgrades.
Apply or OK saves consent; Cancel discards it. There is no first-run prompt. When
enabled, a one-shot timer waits at least three minutes after startup, resume or
unlock, and checks at most once per 24 hours. Failed checks are quiet and wait for
the next daily opportunity. A manual check also advances that deadline. One tray
notification per newer version says “ElevenClock-rs X.Y.Z is available”; clicking
opens the validated release page. Windows may suppress notifications (for example,
Do Not Disturb); they are not retried.

Both buttons support Tab then Enter or Space; status changes are announced to screen
readers. A release-opening failure appears in the Settings status. Closing Settings
cancels a manual check; automatic checks continue without the dialog. Turning the
option off, locking, suspending or pausing cancels automatic work and removes its
wakeup; late results cannot notify. Exit never waits for the network.
Requests time out after ten seconds overall, accept at most 64 KiB, never overlap,
and respect server rate-limit backoff, persisted across restarts.
Managed copies show “managed by your organization” beside the version, hide both
buttons and the automatic checkbox and reject request dispatch, because their launcher handles updates.
See [ADR 0003](../adr/0003-update-checks.md) for data sent and GitHub retention.

The [machine policy](../adr/0003-update-checks.md#machine-policy) `DisableUpdateChecks`
hides the same three controls, takes them out of the tab order and shows “Update checks
are turned off by your organization.” in their place. Nothing else in Settings changes.
An open window follows a policy change. The saved automatic choice stays as it was on
Apply, OK and Reset to defaults, and returns with the checkbox when the policy is removed.

## What's new after an update

The app says what an update brought, however it was installed. It compares versions
stored in the [preferences](preferences.md) with two set in `clock-windows/src/whats_new.rs`
[at release time](../releasing.md#publishing-a-release):

| Version | A PC hears of it | What the user gets |
| --- | --- | --- |
| `NOTES_VERSION`, the latest with changes worth listing | while it is newer than the last version seen and not newer than the running one | The banner in Settings and the clock menu item |
| `HIGHLIGHT_VERSION`, the latest worth a notification (never newer than the above) | on the same terms, if it was not notified before | Also one [Windows notification](interaction.md#notification-after-an-update) |

A user who skips versions still hears of them. A completed first run without a stored
version counts as older than everything; a new installation stores its version with the
first run, or with a first start at sign-in, and hears nothing. A user who never opens
Settings therefore hears of later updates too. A downgrade, or an update that raises neither version, shows
and writes nothing. Damaged, unsupported or unreadable preferences announce nothing. No
network request is made, and the update check, its consent, history and policy play no
part.

**Banner.** While a version is announced, a filled and outlined strip takes the place of
the introduction line above the tabs, so it is beside every page and nothing else moves:
“ElevenClock-rs was updated to X.Y.Z.”, **What's new** and **Dismiss**. It uses the
system's info colours, so high contrast themes apply. The window still starts at the page
tabs; the two buttons come before them in the tab order. They have no access keys, because
no letter of their names is free on every page. The text is announced when Settings opens.
The welcome text of a first run comes first; the banner is there the next time.

**Support page.** A **What's new** button beside the version is there in every mode,
also where the update controls are hidden.

The banner's **What's new**, the Support button, the menu item and a click on the
notification open `https://tjorim.github.io/ElevenClock-rs/docs/whats-new/` in the default
browser, at the entry of `NOTES_VERSION` (`#version-060` for `## Version 0.6.0`; without an
anchor in a build older than it). Opening counts as seen, as does **Dismiss**: the banner
and the menu item go, also from an open window. If the page cannot be opened, they stay
and Settings says so.

## Preview and year-boundary semantics

The preview always shows the current time and the documented examples, with the ISO
week-year each belongs to, so the difference between `%g` (ISO week-year) and `%y`
(calendar year) is visible instead of implied:

| Sample (12:34:56) | `%g%V.%u` (ISO week date) | `%y%V.%u` (Calendar year + ISO week) |
| --- | --- | --- |
| Tue 13 Oct 2026 (ISO week-year 2026, week 42): **the fixture** | 2642.2 | 2642.2 |
| Mon 29 Dec 2025 (ISO week-year 2026, week 1) | 2601.1 | 2501.1 |
| Fri 1 Jan 2027 (ISO week-year 2026, week 53) | 2653.5 | 2753.5 |
| Mon 4 Jan 2027 (ISO week-year 2027, week 1) | 2701.1 | 2701.1 |

![Calendar-year preset](images/settings/calendar-year-preset.png)

The token help beside the editor lists every directive the core accepts (a test
compares it with `format::DIRECTIVES`) and explains that `%G`/`%g` are the year the
ISO week belongs to. Two-line formats show `line 1 ↵ line 2`.

## Messages (always beside the control)

| Input | Message | Where |
| --- | --- | --- |
| `%Q` | "“%Q” is not a supported token. The token list below shows what you can use." | Under the format editor; the token is selected on Apply |
| `%-A` | "“%-A” is not a supported token. A - works only in %-d, %-m, %-j, %-H, %-I, %-M, %-S and %-V." | same |
| trailing `%` | "A % must be followed by a token. Use %% to show a percent sign." | same |
| empty / empty line | "Enter a format, or choose a preset." / "Each line needs some content…" | same |
| three lines, control characters, > 256 characters, > 512 rendered | one sentence each (see `settings_model::format_problem`) | same |
| font `30`, `5`, empty, `abc` | "Font size must be between 6 and 24 pt." | Under the font size |
| extra width `201`, empty, `abc` | "Extra width must be between 0 and 200 px." | Under the Position width and offset fields |
| offset `201`, `-201`, empty, `abc` | "Horizontal offset must be between -200 and 200 px." | same |
| vertical offset `201`, `-201`, empty, `abc` | "Vertical offset must be between -200 and 200 px." | same |
| does not fit | "This does not fit the clock space on the primary taskbar (needs 94 × 40 px, 70 × 48 px available) and a secondary taskbar (…). Use a shorter format or a smaller font size." | Under the format **and** under the font size |

![Fit message](images/settings/font-does-not-fit.png)

**Fit** is measured, not guessed: `Runtime` hands the draft to the same DirectWrite
measurement the overlay surface uses (`Renderer::plan_fit`), against the clock slot
discovered for each taskbar the selection would use, at that taskbar's DPI, using the
same worst-case lines (leap day, ISO week 53, AM/PM). Extra width and a horizontal
offset enlarge the measured text area, so a longer format can fit a wider clock. If a
taskbar has no proven clock slot, or nothing was discovered yet,
there is nothing to measure and Apply is not blocked; the paint path still reports a
later overflow, and Settings shows that as a notice when it is open.

## Implementation notes

* All rules live in the portable `clock_windows::settings_model` (`Draft`,
  `SettingsController`, `Evaluation`, `Problems`, `ApplyOutcome`, `LayoutCheck`) and are
  unit-tested on any OS with a fake store and a fake layout.
* `SettingsWindow` owns the `PreferenceSession` and is serviced from the one message loop.
  Window procedures only queue values; nothing re-enters the runtime from a callback.
* `preferences_store::UnavailableStore` is used when the per-user data folder cannot be
  resolved: the clock runs on defaults, and every save fails visibly instead of being
  lost at the next start.
* Multi-line edit controls send no `EN_CHANGE` when their text is set from outside the
  process (automation, some assistive technology), so the controls, not the
  notifications, are read at the start of every command. Input that arrives as a *sent*
  message never wakes `GetMessageW`, so each queued event also posts a wake message to
  the dialog.

## Fit-check caching

Settings retains one draft format's sampled worst-case candidates. Repeated fit
checks reuse successful measurements while rendered text, selected clock slots,
DPI, font size and the runtime appearance/font revision are unchanged. A different
format replaces the candidate cache; unavailable or failed measurements are never
cached as successful fits. Both caches are bounded to the current draft/check.
Operation-count guards for this cache and for the worst-case resampling are listed in
[contributing](../contributing.md#performance-and-resource-guards).

## Action audit

Audited for issue #82: the existing small typed `interaction::MenuCommand` model
already owns command IDs and the fixed menu. No additional action abstraction is
needed for current behavior.

| Entry points | Policy and dispatch owner | Existing evidence |
| --- | --- | --- |
| Clock right click; tray mouse, keyboard and context-key activation | Queue `Interaction::Menu`; native pump routes to `UserAction::ShowMenu`; `interaction::menu_items` and `Runtime::command` share Settings, Pause/Resume and Exit | `tray` decoder tests; `runtime/tests.rs` menu dispatch and tray coalescing tests |
| Clock click; screen-reader Invoke | Queue activation; runtime checks the current overlay and activation gate before the chosen click action | `interaction` press/gate/queue tests and runtime activation tests; hosted overlay harness for native input/UIA |
| Menu Settings; second-instance launch | Native show request converges on `SettingsWindow::show_or_focus`; an existing draft is retained | Settings desktop harness for window/focus behavior |
| Menu Exit; Settings Exit; host close/session end | Menu calls runtime quit; Settings/host queue Exit, pumped as `Input::Quit`; runtime owns teardown | Runtime menu-exit, quit and end-session tests; lifecycle harness for native teardown |
| Apply/OK; Reset; Cancel/close | Settings controller owns validation/save/recovery; OK closes only after success, Reset stages a draft, Cancel discards it | `settings_model` and `preferences_store` portable tests; Settings desktop harness |
| GitHub Releases / Check now | Settings queues owned commands; managed mode and the machine policy guard both UI and native request dispatch. GitHub Releases opens the validated release URL; Check now starts one cancellable worker and posts a result wakeup | Portable response, version, backoff and cancellation-policy tests; Windows-only WinHTTP loopback tests for response decoding, redirects, rate limits, streamed overflow, deadlines, cancellation and callback cleanup; desktop harness checks accessible names and tab order; `scripts/test-rust-update-policy.ps1` checks the machine policy. Live GitHub/offline behavior and screen-reader announcements require Windows desktop verification |
| Startup checkbox; Support Refresh/Copy | Separate typed startup/support policies, serviced outside callbacks; startup changes require explicit user action | Startup/support portable tests and native registry/clipboard tests |

Pause/Resume is available through the shared menu; Settings does not duplicate it.
Settings opening and Exit are unconditional requests, so their small native adapters
contain no competing availability policy. Unsupported preference versions disable
saving in the Settings model and remain protected at the store boundary. These
layers enforce different boundaries rather than duplicating action policy.
Revisit this audit when adding an entry point or conditional action; centralize
proven shared availability/behavior in portable typed logic and test every affected
source. Do not unify draft commands, OS registration and clock actions speculatively.
