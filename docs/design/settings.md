# Settings and the preference flow

The window is drawn by the app ([why](../decisions.md#drawing-without-a-ui-library)). It
follows the Windows mode for apps, the accent colour and high contrast.

## What the user gets

![The Settings window on the Clock page](images/settings/clock.png)

One window with a page list on the left (`Ctrl+Tab`, `Ctrl+Shift+Tab` and
`Ctrl+PageUp/PageDown` also switch pages) and, above the first three, a preview of the clock on
a taskbar. A page that does not fit scrolls.

| Page | Contents |
| --- | --- |
| Clock | Format editor with buttons that insert its parts and a list of every token; the list for a [second time zone](#second-time-zone), while a format asks for one; a switch for the [day and month names of Windows](#day-and-month-names); a list to start from a preset or a saved clock; a switch for the [tooltip](interaction.md#tooltip) and its format; font family (the installed ones), maximum size, bold, italic, alignment, text colour and [background colour](#custom-background-colour); saved clocks and template links, with or without the calendar ([details](templates.md)) |
| Position | Where the clock goes ([details](#position-page)) |
| Calendar | What a left click opens: the Windows calendar (default), the [ElevenClock calendar](interaction.md#elevenclock-calendar) or a program or document. With the ElevenClock calendar, its [layout](interaction.md#layout), [view](interaction.md#views) and [theme](../calendar-themes.md), and a picture of it in the preview |
| General | Login startup ([details](startup.md)), template links, [What's new](#whats-new-after-an-update) and the [automatic update check](#version-and-update-checks) |
| Support | Status, the report and Copy diagnostics ([details](diagnostics.md)), the app version and the [update check](#version-and-update-checks) |

Below every page are the status line and the buttons for the whole window: **Reset to
defaults**, **OK**, **Cancel** and **Apply**. **Exit ElevenClock-rs** is below the page list.

Text fields are standard Windows edit controls inside a drawn frame, and bring their own
screen-reader support. Everything drawn has its own UI Automation element, and messages and
the status line are live regions.

Nothing of Settings exists while it is closed: no window, window class, renderer, timer, or
list of fonts, themes or saved clocks. A page reads what only it needs when it is shown.
Windows keeps some of the memory that the window used in the process heap, although it is free.
Some seconds after a close, a [recovery poll](lifecycle.md#fallback-polling-rates-and-timers)
asks it to give that back (`HeapOptimizeResources`): not at once, because Settings is often opened
again soon. Inside another program this is not done, because the heap is also that program's.

### Custom background colour

Off by default. Without it, the clock has the color of [its taskbar](rendering.md#matching-the-taskbar),
and there is no theme to choose. With it, that color is replaced. Without
a custom text colour the text is black or white, whichever has more contrast with it. A
chosen text colour is kept; if the two chosen colours are hard to read together (a
contrast below 4.5 to 1), the page says so below them, without blocking Apply.

| Where | Color |
| --- | --- |
| The clock, a second clock, and a clock off the taskbar | The custom background |
| A covered notification area that is part of the clock's window | The custom background |
| The cover over the Windows clock, or over the notification area alone, when the clock is elsewhere | As before: it blends into the taskbar |

The taskbar's 1px edge line, which the clock otherwise repeats, is not drawn over a
custom background. The taskbar is then read only where such a cover needs it.

### Position page

| Setting | Effect |
| --- | --- |
| Clock on the left | Places the visible clock at the left edge (the top end of a side taskbar). Disabled while a second clock is on, which already uses both ends |
| Second clock | One clock stays in the Windows clock's place and another appears at the far end. It is left out when the taskbar has no room for it |
| Cover the Windows clock | Off by default. Applies, and is enabled, only when the custom clock is not in the Windows clock's place: on the left, at the other edge of the screen or moved by a vertical offset. The original clock stays visible unless it is turned on. If a left placement cannot sit off the Windows clock while covering is off, covering stays off and the custom clock uses the remaining taskbar space |
| Cover the notification area | Grows the overlay across the tray buttons; a click in the covered strip opens the notification center, and Show Desktop stays visible and clickable |
| Extra width, Offset | Extra width 0–200 px (96-DPI units, scaled by the taskbar DPI) widens the visible clock; the offset −200–200 px shifts it sideways, or along a side taskbar. Invalid values block Apply |
| Clock location | On the taskbar (default), top of the screen or bottom of the screen. Choosing the edge that already holds the taskbar is the same as the taskbar |
| Vertical offset | −200–200 px, scaled like the offset. On a horizontal taskbar a non-zero value moves the clock off the taskbar's row; with a side taskbar it moves the clock along the bar. An invalid value blocks Apply |
| Pin to desktop | Keeps a clock that does not overlap the taskbar behind other windows. It has no effect on a clock that is on the taskbar |

A clock never covers Show Desktop, and a clock moved off the taskbar stays on its own
display.

### Flow

| Action | Result |
| --- | --- |
| Edit anything | Draft only. Messages and the preview update as you type; nothing is live or saved. **Apply** enables once the draft differs from what is live |
| **Apply** | Validate, check fit, **save**, and only then tell the running clock (`Input::Preferences`). The clock changes without a restart; the window stays open and says "Settings applied." |
| **OK** | Apply, then close. With no changes it simply closes |
| **Cancel**, Esc, the close button, `Alt+C` | Discard the draft and close. The clock keeps running |
| **Reset to defaults** | Stage the defaults in the controls. Nothing is saved until Apply; Cancel drops them |
| Save fails | "Settings were not saved. … Your previous settings are preserved." The live clock is unchanged, the draft stays editable, the window stays open and Apply can simply be retried |
| Invalid draft | Apply refuses, says so, moves the keyboard to the first problem, on whichever page it is, and selects the offending token |
| Damaged saved data | A notice at the bottom; defaults are shown. Apply asks for confirmation, keeps a copy of the damaged data, then saves. Declining changes nothing |
| Saved data from a newer version | Everything is disabled and the notice says saving is turned off; the data is never overwritten |
| First launch | Welcome text; first-run completion is stored internally when the window is dismissed. Later launches show the normal text. A login-style start never opens Settings |
| Launch while running / tray or clock menu **Settings** | The running instance shows or focuses the one window. An already-open window keeps its unsaved edits |
| A [template link](templates.md) is opened | It opens or focuses the window and waits in the link field, with a list of what it would change, for **Review template** |
| **Exit ElevenClock-rs** | Explicit: removes the overlay, tray icon and helper. Closing never exits |
| The window fails or cannot be opened | It is logged and closed; the clock keeps running |

## User guide

**User guide** on the Support page opens the [user guide](../user-guide.md) on the website in
your default browser, also in a managed copy. A page that cannot be opened is reported on the
page. When the clock is part of another program the button is not there: the guide is about
ElevenClock-rs, and that program explains its own clock.

## Version and update checks

The Support page shows the running app version, the same Cargo workspace version as in the
executable's file properties. **GitHub Releases** opens
[GitHub Releases](https://github.com/tjorim/ElevenClock-rs/releases/latest) in your default
browser. **Check now** makes one request; the disabled button shows “Checking…” while
Settings remains usable. The status then says “You have the latest version.”, “Version
X.Y.Z is available”, or “Couldn't check for updates.” An available result makes GitHub
Releases open that release's page, and says how to update: run the new setup, or exit and
replace the portable exe. A release page that cannot be opened is reported in the status.

**Check for updates automatically** starts unchecked for new installs and upgrades. Apply or
OK saves that consent; Cancel discards it. There is no first-run prompt. A notification
says “ElevenClock-rs X.Y.Z is available”, once per version, and a click on it opens the
release page. Windows may suppress it, for example with Do Not Disturb; it is not retried.
Closing Settings cancels a check by hand; automatic checks go on without the window.

Managed copies show “managed by your organization” beside the version and have neither
button nor the switch. Under the
[machine policy](../privacy.md#machine-policy) `DisableUpdateChecks`, the same controls give
way to “Update checks are turned off by your organization.” The saved choice stays as it was
on Apply, OK and Reset to defaults. The rules of the request and its scheduling are in
[update checks](update-check.md).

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

**Banner.** While a version is announced, a card above the pages says “ElevenClock-rs was
updated to X.Y.Z.”, with **What's new** and **Dismiss**. The welcome text of a first run
takes its place first; the banner is there the next time.

**General page.** A **What's new** button is there in every mode, also where the update
controls are absent.

The banner's **What's new**, the General button, the menu item and a click on the
notification open `https://tjorim.github.io/ElevenClock-rs/docs/whats-new/` in the default
browser, at the entry of `NOTES_VERSION` (`#version-060` for `## Version 0.6.0`; without an
anchor in a build older than it). Opening counts as seen, as does **Dismiss**: the banner
and the menu item go, also from an open window. If the page cannot be opened, they stay
and Settings says so.

## Day and month names

**Use day and month names from Windows** is offered only while the draft writes such names:
the clock format, the tooltip format while the tooltip is on, or the ElevenClock calendar. A
format with a mistake counts as it last did, so that the row does not come and go while
typing. Hiding it leaves the choice as it is. It sits below the format, because it changes what
the format writes. It is off by default, so that nothing changes on an upgrade. The names
are read only while the switch is on, at start and when the regional format changes
(`WM_SETTINGCHANGE` with `intl`), and never on a tick. If Windows does not give all of
them, all are English and the log says so once. The names are never saved, and links
carry only the format.

## Second time zone

**Second time zone** is shown only while the clock format, or the tooltip format while the
tooltip is on, has a `%{` part. As for the names switch, a format with a mistake counts as
it last did. It lists the zones of Windows with their Windows display names, west to east
by standard offset and then by name, as Windows' own settings do. They are read when a
format first asks for one. Every name starts with its offset, so typing also finds a later
word of a name, such as a city.

| Saved zone | The list shows | Below it | Apply |
| --- | --- | --- | --- |
| None | "Choose a time zone" | "Choose a time zone for the part between %{ and %}." | Refused, with the keyboard moved to the list |
| On this PC | Its name | | |
| Not on this PC | "&lt;key name&gt; (not on this PC)" | "This PC does not have the saved time zone. The clock shows -- for it until you choose another one." | Allowed, and keeps it |

Hiding the list keeps the choice. **Reset to defaults** removes it. A share link does not
carry it.

## Preview

The preview draws the draft on a taskbar in the colours of the taskbar under the window,
with the clock space the running clock measured there. It shows the current time. While the
draft is invalid it keeps the last valid clock, dimmed.

The tooltip is drawn above the clock only while its format has the keyboard, and follows the
same rules. The strip always has room for it, so that the page does not move when the format
gets the keyboard; more lines make the strip higher.

The list of tokens beside the editor has every directive the core accepts (a test compares
it with `format::DIRECTIVES`) and explains that `%G`/`%g` are the year the ISO week belongs
to.

## Messages (always beside the control)

| Input | Message | Where |
| --- | --- | --- |
| `%Q` | "“%Q” is not a supported token. The list under More… shows what you can use." | Under the format editor; the token is selected on Apply |
| `%-A` | "“%-A” is not a supported token. A - works only in %-d, %-m, %-j, %-H, %-I, %-M, %-S and %-V." | same |
| trailing `%` | "A % must be followed by a token. Use %% to show a percent sign." | same |
| `%{%H` | "A part that starts with %{ needs a %} where it ends." | Under the format editor; the `%{` is selected on Apply |
| `%H%}` | "There is no %{ before this %}." | same |
| `%{a%{` | "Close the part with %} before you start another with %{." | same |
| `%{%}` | "Put something between %{ and %}, such as %{%H:%M%}." | same |
| a part and no zone chosen | "Choose a time zone for the part between %{ and %}." | Under **Second time zone** |
| the same mistakes in the tooltip format | the same sentences | Under the tooltip format; only while the tooltip is on. It is not measured against the taskbar |
| empty / empty line | "Enter a format, or choose a preset." / "Each line needs some content…" | same |
| control characters, > 256 characters, > 512 rendered | one sentence each (see `settings_model::format_problem`) | same |
| font `30`, `5`, empty, `abc` | "Font size must be between 6 and 24 pt." | Under the font size |
| extra width `201`, empty, `abc` | "Extra width must be between 0 and 200 px." | Under the Position width and offset fields |
| offset `201`, `-201`, empty, `abc` | "Horizontal offset must be between -200 and 200 px." | same |
| vertical offset `201`, `-201`, empty, `abc` | "Vertical offset must be between -200 and 200 px." | same |
| does not fit | "This does not fit the clock space on the primary taskbar (needs 94 × 40 px, 70 × 48 px available) even at 6 pt. Use a shorter format or fewer lines." | Under the format and the font size |

**Fit** is measured, not guessed: `Runtime` hands the draft to the same DirectWrite
measurement the overlay surface uses (`Renderer::plan_fit`), against the clock slot
discovered for each taskbar the selection would use, at that taskbar's DPI, using the
same worst-case lines (leap day, ISO week 53, AM/PM). Extra width and a horizontal
offset enlarge the measured text area, so a longer format can fit a wider clock. If a
taskbar has no proven clock slot, or nothing was discovered yet,
there is nothing to measure and Apply is not blocked; the paint path still reports a
later overflow, and Settings shows that in its status line when it is open.

## Implementation notes

* All rules live in the portable `clock_windows::settings_model` (`Draft`,
  `SettingsController`, `Problems`, `ApplyOutcome`, `LayoutCheck`) and are unit-tested on any
  OS with a fake store and a fake layout.
* `settings_window` is split the same way: layout, focus, keys, drawing commands and the
  page logic (`session`) are portable; the window and UI Automation are Windows code.
* Apply asks its host for one thing besides the fit check: the
  [theme file](templates.md#colors-of-a-link-become-a-theme-file) for colors that came with a
  link. It is written before the preferences that name it.
* The app side is `settings_app`. It owns the `PreferenceSession` while no window is open,
  the update checks and their notification, and lends the open window a `session::Host`
  for each call. Nothing is kept from it between calls.
* One message loop serves the clock and the window. Window procedures only queue values.
  What the window asks of the runtime (applied preferences, an update check) is noted and
  done after its call has returned, outside the boundary that catches the window's panics.
* Turns of the wheel that are already waiting share a frame, because drawing can be slow, as
  without a graphics card, and the clock runs on the same thread. Windows asks for that frame,
  so it also comes in a message loop that is not ours. Other input has it drawn first.
* `preferences_store::UnavailableStore` is used when the per-user data folder cannot be
  resolved: the clock runs on defaults, and every save fails visibly instead of being
  lost at the next start.

## Inside another program

A program that contains the clock (`runtime::native::RunOptions`) can use this window as its
own, so that people see one window for one program (`container::Container`):

* Its pages come after Clock, Position and Calendar in the page list, and before General and
  Support. The window opens on Clock, which starts with the program's switch for it. The program
  describes its pages as plain rows (switch, choice, color, line of text, button, text to read);
  layout, keys, themes and the screen reader are the window's.
* A page can have a list whose selected entry its rows are about (`container::List`). Both show side
  by side and scroll on their own, and the arrow keys select as they go. In a window too narrow
  for both, choosing an entry shows the rows, with a button back to the list; there the arrow keys
  only move, because the list would go away under the keyboard. The window opens wider inside
  another program, so that both fit.
* Those rows act at once. The program keeps its own settings, so Apply, Cancel and Reset stay
  the clock's. The window asks for the rows again after each change and shows what it gets.
  Every keystroke in a line of text is a change, so the program decides when a text is
  complete, and says below it what is wrong. Enter there does not close the window.
* The program can open Settings at one of its pages with the keyboard in one of its fields,
  and the clock's calendar without a clock. Both are messages to the host window, like its
  other requests, so that they come after whatever the clock is doing. With the clock off,
  the run lasts until both are closed.
* The program can have a guide for new users (`container::Guide`): a window of its own with one
  page at a time, and Back and Next instead of the page list and the footer. It is built from the
  same parts as Settings, but neither turns into the other: a link in the guide, or its button on
  **General**, closes the one and opens the other, and asks first if edits would be lost. Only one
  is open at a time, because both change the same draft. A page is made of the
  program's rows, pictures and text, and of parts that are the clock's: the preview, the calendar,
  **Start with Windows**, and questions that write the format (`clock_core::questions`). Text has
  no border, so that it does not look like a button.
  * **Next** applies what the page changed about the clock, so the taskbar follows. A page with a
    mistake stays. **Start with Windows** changes at the end.
  * For a new user the format starts as the answers' defaults, and **Start with Windows** starts
    on, unless Windows has it disabled. Nothing is saved before the first Next, and **Maybe later**
    leaves the first start as it was. An existing clock stays as it is.
  * The calendar shows while its switch is off, so that people can judge it. Turning the switch off
    again brings back what a click did before.
  * The program opens the guide with `WM_SHOW_GUIDE`, and hears whether it was finished
    (`Container::guide_ended`). **General** has a button to open it again.
* The program hears when the window has closed (`Container::settings_closed`), so that it can let go
  of what only its pages need. Only the clock knows this: the window is not the program's own.
* The title and Exit carry the program's name, and **Start with Windows** uses its `Run` value.
* Update checks, template links and the banners are left out, because they are about
  ElevenClock-rs as a program. So is Pause in the clock's menu: the program has a switch.
* `WM_SHOW_CLOCK` turns the clock off and on while the window stays open. Settings also opens
  with the clock off; the run then ends (`ExitAction::Idle`) when the window closes.

## Fit-check caching

While Settings is open, the runtime retains one draft format's sampled worst-case
candidates. The clock and the fit check share one list while their formats, names
included, are equal, so Apply does not sample again: a long format's list is over a
megabyte. The runtime forgets the draft's candidates and measurements once the window
is gone. Repeated fit checks reuse successful measurements while rendered text,
selected clock slots, DPI, font size and the runtime appearance/font revision are
unchanged. A different format replaces the candidate cache; unavailable or failed
measurements are never cached as successful fits. Both caches are bounded to the
current draft/check. Operation-count guards for this cache and for the worst-case
resampling are listed in [contributing](../contributing.md#performance-and-resource-guards).

## Action audit

Audited for issue #82: the existing small typed `interaction::MenuCommand` model
already owns command IDs and the fixed menu. No additional action abstraction is
needed for current behavior.

| Entry points | Policy and dispatch owner | Existing evidence |
| --- | --- | --- |
| Clock right click; tray mouse, keyboard and context-key activation | Queue `Interaction::Menu`; native pump routes to `UserAction::ShowMenu`; `interaction::menu_items` and `Runtime::command` share Settings, Pause/Resume and Exit | `tray` decoder tests; `runtime/tests.rs` menu dispatch and tray coalescing tests |
| Clock click; screen-reader Invoke | Queue activation; runtime checks the current overlay and activation gate before the chosen click action | `interaction` press/gate/queue tests and runtime activation tests; hosted overlay harness for native input/UIA |
| Menu Settings; second-instance launch | Native show request converges on `settings_app::Settings::show`; an existing draft is retained | Settings desktop harness for window/focus behavior |
| Menu Exit; Settings Exit; host close/session end | Menu calls runtime quit; Settings/host queue Exit, pumped as `Input::Quit`; runtime owns teardown | Runtime menu-exit, quit and end-session tests; lifecycle harness for native teardown |
| Apply/OK; Reset; Cancel/close | Settings controller owns validation/save/recovery; OK closes only after success, Reset stages a draft, Cancel discards it | `settings_model` and `preferences_store` portable tests; Settings desktop harness |
| GitHub Releases / Check now | Settings queues owned commands; managed mode and the machine policy guard both UI and native request dispatch. GitHub Releases opens the validated release URL; Check now starts one cancellable worker and posts a result wakeup | Portable response, version, backoff and cancellation-policy tests; Windows-only WinHTTP loopback tests for response decoding, redirects, rate limits, streamed overflow, deadlines, cancellation and callback cleanup; `scripts/test-rust-update-policy.ps1` checks the machine policy. Live GitHub/offline behavior and screen-reader announcements require Windows desktop verification |
| Startup switch; Support Refresh/Copy | Separate typed startup/support policies, serviced outside callbacks; startup changes require explicit user action | Startup/support portable tests and native registry/clipboard tests |

Pause/Resume is available through the shared menu; Settings does not duplicate it.
Settings opening and Exit are unconditional requests, so their small native adapters
contain no competing availability policy. Unsupported preference versions disable
saving in the Settings model and remain protected at the store boundary. These
layers enforce different boundaries rather than duplicating action policy.
Revisit this audit when adding an entry point or conditional action; centralize
proven shared availability/behavior in portable typed logic and test every affected
source. Do not unify draft commands, OS registration and clock actions speculatively.
