# Clock actions, tray and accessibility

## Action behavior table

| Source | Result | Notes |
| --- | --- | --- |
| Left press **and** release inside an overlay | The configured click action (Settings → Interaction): the Windows calendar (default — a single `SendInput` batch Win down, N down, N up, Win up), the [ElevenClock calendar](#elevenclock-calendar) or `ShellExecuteW "open"` on the user's launch path (surrounding quotes are dropped) | Mouse capture pairs press and release; release outside the slot or lost capture does nothing. A failed launch keeps the overlays, logs one generic line (no path) and shows a tray balloon, held until the icon returns if it is missing. When the clock is on the left of the taskbar and the Windows clock is covered, a click on that cover does the same thing. When covering is off, a click on the Windows clock reaches Windows |
| A second activation within 400 ms | Ignored | Win+N toggles the flyout; a double click must not open and close it |
| A click inside the grown notification-area strip ("Cover the notification area" on) | The overlay owns the click and opens the notification center (the Win+N batch the calendar action already sends): `HTTRANSPARENT` fallthrough proved unreliable for clicks on the field shell, so the strip is an ordinary part of the window and the loop synthesizes the action | One window, no extra surface; the tray buttons under the strip are not clickable; Show Desktop is never covered |
| Calendar or notification-center activation while Ctrl, Shift, Alt, Win or N is physically held | Nothing sent, overlay unchanged, cooldown not consumed | A held modifier would form a different shortcut; the user's keys are never released by the app. A configured program or document launches regardless |
| `SendInput` inserts fewer than four events | Accepted key-downs are released, then **all overlays are hidden** and `Reason::ActionFailed` is recorded; no retry | The native clock stays reachable. Pause then Resume (or an Explorer restart) tries again |
| Right click / touch press-and-hold on the overlay | Fixed menu at the pointer | `WM_CONTEXTMENU`, one menu per gesture |
| Tray icon: context menu, mouse select, keyboard select (`NIN_SELECT`, `NIN_KEYSELECT`, `WM_CONTEXTMENU`) | The same fixed menu at the icon's anchor | Win+B reaches the notification area from the keyboard; a menu that just closed is not reopened by the second event Windows may send |
| Menu **Settings** | `Platform::open_settings` → loop → `SettingsWindow::show_or_focus` | Never a second window |
| Menu **Check taskbars again** | Runs the same bounded discovery as Settings → Support → Refresh status | If a checked taskbar still has an unverified clock, the tray notification points to Settings → Support |
| Menu **Pause clock replacement** / **Resume clock replacement** | Core `Event::SetPaused`: every overlay is hidden (native clock shows) / shown again; tooltip reads "ElevenClock (paused)" | Session only: not persisted, a new process starts running |
| Menu **What's new in X.Y.Z**, second, only while an update is [announced](settings.md#whats-new-after-an-update) | Opens the website's page of changes; X.Y.Z is the announced version | Its first letter is its key, like the other items' |
| Menu **Exit** | `Quit`: overlays, tray icon, hooks and helper are removed; native clock untouched | Same path as the Settings Exit button |
| UIA **Invoke** on the overlay element | Same as a left click (queued to the UI thread) | See below. The Windows-clock cover is not in the UIA tree |
| Anything while paused, fullscreen-hidden, faulted, or for a stale generation | Ignored | The runtime re-checks the reducer's `OverlayState` before acting |

Out of scope and absent: double/middle-click customization, keyboard
shortcuts beyond standard menu navigation, a duplicated notification counter, shell
injection, synthetic mouse relay. The menu's commands are fixed (`MenuCommand`).

## Calendar strategy

On tested builds, UIA `Invoke` on the native clock returned success without opening the
flyout, while one deliberate Win+N opened it.
The production action is therefore the deliberate keyboard batch only. It runs on the UI
thread, needs no COM and cannot block the message loop; UIA is not used to *discover* or
*invoke* the native clock from the click path. If a later build proves a supported UIA
invoke, only `Platform::open_calendar` changes.

## ElevenClock calendar

*Open the ElevenClock calendar* (Settings → Interaction) opens the app's own month pop-up
with ISO week numbers (`clock-windows::calendar`) instead of the Windows calendar, in one of
four [views](#views). It is
not the default. A left click then no longer opens Windows notifications: Win+N does, as
does a click on the covered notification area. It has keyboard and screen-reader support
(below), which nobody has listened to with Narrator yet. With this action:

| Event | Result |
| --- | --- |
| Calendar click | The pop-up opens beside the clicked window (clock, second clock or Windows-clock cover), inside that monitor's work area, and takes the focus |
| Second click on the same window | Closes it; it does not reopen |
| Click on another clock window | Closes it and opens beside that one |
| Escape, or focus going elsewhere | Closes it. A click that arrives within 400 ms of a focus loss is ignored |
| It closes while it has the focus (Escape, the clock) | The focus returns to the window that had it before. After a click elsewhere it stays where the user put it |
| Menu, notification-area strip | Closes it first |
| Another click action is applied in Settings | Closes it |
| Clock paused, fullscreen-hidden, faulted, moved or gone; session lock; Explorer restart; display, work-area or DPI change; sleep; exit | Closes it |
| Auto-hide taskbar sliding away | Stays open |
| Midnight, clock, appearance or clock format change | Redrawn by the existing clock and signal wake-ups |
| Another theme or [layout](#layout) is applied in Settings | Redrawn, with the text of its spacing; if its size changed, placed beside the same clock again |
| Windows refuses it the focus | Logged, and it stays open without the keyboard. A click on it gives it the keyboard; until then only a second click on the clock closes it |
| It cannot be created or drawn | Logged, and the Windows calendar opens instead. The overlays stay |

### Layout

Settings → Interaction has five choices for the pop-up: its spacing, its [view](#views),
the week numbers, the Today button, and the selected day with Copy. The default is one
month in comfortable spacing with every part shown.

| Spacing | Window and days at 100% scaling | Text (title, buttons, days, week numbers) |
| --- | --- | --- |
| Compact | 280 by 298 pixels, days 32 by 26 | 11, 10, 9 and 8 pt |
| Comfortable | 302 by 344 pixels, days 34 by 30 | 11, 10, 9 and 8 pt |
| Large | 392 by 454 pixels, days 44 by 40, buttons 36 high | 14, 13, 12 and 11 pt |

Where the chosen spacing does not fit, the pop-up uses the largest smaller one that does,
and compact if none does. It fits when the whole window is inside the work area of the
clock's display with the 8 pixel gap (at 100%) beside the clock, without covering it. This
is decided at opening and when Settings are applied to an open pop-up; the saved choice
does not change.

Sizes are of one month with week numbers. Without them the window is 240, 262 and 340
pixels wide, as high as before.

| Choice | Effect |
| --- | --- |
| Show week numbers off | The `Wk` header, the numbers and the line beside them are left out, and the window is narrower by that column. The week still starts on Monday |
| Show Today button off | The button is left out. **T** still goes to today |
| Show selected day and Copy off | Both are left out. **Ctrl+C** still copies the selected day |

The window ends below the last part shown; without both the Today button and the selected
day there is no footer or divider. Hiding week numbers changes only the pop-up: a selected
day whose format has an ISO week still shows it.
A hidden part is not drawn, cannot be clicked, is passed over by Tab and is not in the UI
Automation tree. If it had the keyboard when the choice was applied, the keyboard moves to
the selected day.

### Views

| View | Shows | Months are told apart by |
| --- | --- | --- |
| One month (default) | Six weeks of the selected day's month | Dimmed days of the neighbouring months |
| [Continuous weeks](#tall-views) | Ten weeks in one grid | A strip of month names, a stepped line and dimming |
| [Months, stacked](#tall-views) | Ten rows of the previous, current and next month below each other | A heading per month and dimming |
| [Months, side by side](#months-side-by-side) | Three whole months beside each other | A title per month |

**Where a view does not fit.** A view other than one month is shown only if the window
fits beside the clock (as above) in the chosen spacing. Otherwise the pop-up shows one
month, in the chosen spacing or the largest smaller one that fits, and compact if none
does. So the view gives way before the spacing: large spacing on a display without room
for a large tall view shows one large month, not a comfortable tall one. A narrow or short
display, a side taskbar or a high scaling can all leave too little room. It is decided at
opening and when Settings are applied to an open pop-up; the saved choice does not change.

#### Tall views

Both tall views always have ten rows of days, so the window keeps its height while the
month changes. The current month is the selected day's; days of other months are dimmed
(in high contrast, where dimmed text has the same color, they are smaller). Selecting a
day of another month, by a click, a key, a button, the wheel or Today, makes that month
current and rebuilds the rows around it, as in one month.

| Spacing | Continuous weeks | Without week numbers | Months, stacked | Without week numbers |
| --- | --- | --- | --- | --- |
| Compact | 300 by 402 pixels | 260 by 402 | 280 by 468 | 240 by 468 |
| Comfortable | 326 by 464 pixels | 286 by 464 | 302 by 542 | 262 by 542 |
| Large | 422 by 614 pixels | 370 by 614 | 392 by 716 | 340 by 716 |

Sizes are at 100% scaling with every other part shown.

**Continuous weeks** are the six rows of one month with two more weeks before and after.
A strip left of the week numbers has one segment per month with its name, reading from
bottom to top, and the current month's segment is emphasized. A week belongs to the month
of its Thursday, as ISO weeks belong to a year. The name has its year where that fits the
segment, and always in January; otherwise it is the short name, and it is cut at the
segment's edges with a font too wide even for that. A line along the cell edges steps
between the days of two months at each 1st. The strip stays with week numbers hidden.

**Months, stacked** have the weekday headers once, at the top, and a heading with month
and year before the rows of each month. The current month has all its 4 to 6 rows. The
rest of the ten are split between the previous month's last weeks and the next month's
first ones, with the larger half before. A month shows only its own days; the other cells
are blank, as [side by side](#months-side-by-side).

At the ends of the supported range (January 1900 and December 9998) the rows before or
after it are still shown, with their days disabled.

#### Months, side by side

The previous and next month are beside the selected day's, which is in the middle when the
pop-up opens. Each month has its title, weekday headers and week numbers. There is one
selected day, one pair of month buttons, at the right, and one footer. Spacing and hidden
parts apply to all three.

| Spacing | With week numbers | Without |
| --- | --- | --- |
| Compact | 840 by 298 pixels | 720 by 298 |
| Comfortable | 906 by 344 pixels | 786 by 344 |
| Large | 1176 by 454 pixels | 1020 by 454 |

Sizes are at 100% scaling with every other part shown.

**Blank days.** A month shows only its own days. The cells before its first and after its
last day are empty: nothing is drawn, a click does nothing and no element is there. So each
date is on screen once. A week that spans two months has its number beside both, and a row
without a day of its month has none.

**When the months move.** A new day that is on screen is selected where it is; the months
move only to keep the selected day on screen.

| Change | The months |
| --- | --- |
| A click, an arrow key, Home or End to a day on screen | Stay |
| An arrow key, Home or End past the first or last month | Move by one, so that the new day's month is the first or last |
| Previous or next month (button, wheel or Page Up / Page Down) | All move by one, and the selected day with them, in the same place among the three |
| Previous or next year | The same, by twelve |
| Today, **T**, or midnight following today | Stay if today's month is on screen. Otherwise it is put in the middle |
| This view chosen, or given room, while open | The selected day's month is in the middle |

At the ends of the supported range three real months are still shown, with the selected
day's month at the side.

### The selected day

Unless it is [hidden](#layout), below **Today** the pop-up shows the selected day in the clock format, with a **Copy**
button. The [format rule](../../crates/clock-core/FORMAT.md#a-day-without-a-time) leaves
out lines with a time. Only **Copy** and Ctrl+C copy; selecting a day never does.

| Case | What happens |
| --- | --- |
| More than two lines | The first two are shown, the second ending in `…` |
| A line wider than the box | It is cut with `…` |
| Copy | The whole text goes to the clipboard, with Windows line ends, also what the box cuts off |
| It worked | The button reads **Copied** until another day is selected or the text changes |
| It failed | The box says why, and whether the clipboard was cleared, instead of the day, until then |

With the selected day hidden, a copy that worked shows nothing; the copy status still
tells a screen reader. A failed copy is also written in place of the month title (side by side, that of the
selected day's month), until another day is selected.

There is no timer behind the confirmation. Copying uses the same clipboard code as
**Copy diagnostics**: it waits at most about 40 ms for another program to let go.

### Keyboard

The keyboard starts on the grid, at today. Tab and Shift+Tab go around previous month,
next month, the grid, **Today** and **Copy**, in that order; moving between them does not change the
date. Hidden ones are passed over. One of them always shows a frame: around the focused button, or around the selected
day when the grid has the keyboard. A mouse press moves the keyboard to what was pressed.

| Key | Result |
| --- | --- |
| Arrow keys (grid) | Previous or next day; the same day in the previous or next week |
| Home / End (grid) | First or last day of the week |
| Page Up / Page Down (grid) | Previous or next month; side by side, [all move](#months-side-by-side) |
| Shift or Ctrl with Page Up / Page Down (grid) | Previous or next year |
| Enter or Space (button) | Presses it |
| T | Today |
| Ctrl+C | Copies the selected day; holding it copies once |
| Escape | Closes the pop-up |

The date keys act only while the grid has the keyboard, as in the
[ARIA date-grid pattern](https://www.w3.org/WAI/ARIA/apg/patterns/dialog-modal/examples/datepicker-dialog/);
T, Ctrl+C and Escape belong to the window and act everywhere.

The month buttons show left and right arrows, and up and down arrows in the tall views;
their names, places and keys are the same in every view.

### Mouse wheel

In every view one notch of the wheel over the pop-up moves one month, as the month
buttons do: away from the user to the previous month. Smaller turns, as a precision
touchpad sends, add up to a notch; turning back drops what was left, and so does closing.
Several notches in one message move several months and draw once. The keyboard stays
where it is.

### Website preview

[Design your clock](https://tjorim.github.io/ElevenClock-rs/design/?tab=calendar) draws the
calendar again in HTML. Its dates are tested against the app's: a test makes
`crates/clock-core/tests/fixtures/calendar-vectors.json` from the calendar's state, and the
website's tests read it. Sizes, colors and input rules are a copy and are changed by hand.

The preview differs in these ways:

- The browser draws the text, so it can look a little different.
- It stays open: there is no Escape, placement or focus handling of a window.
- A view that does not fit is scaled down, or scrolls sideways. The app shows one month.
- *Follow the clock* goes by the clock theme, or the browser's light or dark mode. It
  cannot sample the taskbar, and there is no custom clock background.
- The wheel is left to the page when a scroll only passes over the calendar.

### Screen reader

The pop-up has its own UI Automation provider (`calendar/tree.rs` says what there is,
`calendar/provider.rs` serves it). Names are English, like the clock.

| Element (control type) | Name | Patterns |
| --- | --- | --- |
| Window (Pane) | `Calendar` | |
| ├─ Month title (Text, polite live region) | `December 2026` | |
| ├─ Buttons | `Previous month`, `Next month`, `Today`, `Copy` | Invoke |
| ├─ Selected day (Text) | `2642.2`; lines are joined with `, ` | |
| ├─ Copy status (Text, polite live region) | `Copied to the clipboard.` or why not; empty and out of the control view before a copy | |
| └─ Grid (Calendar), 6 rows by 7 columns | `December 2026` | Grid, Table, Selection (one day, required) |
| &nbsp;&nbsp;&nbsp;├─ Column headers (HeaderItem) | `Monday` to `Sunday` | |
| &nbsp;&nbsp;&nbsp;├─ Row headers (HeaderItem), unless hidden | `Week 49` | |
| &nbsp;&nbsp;&nbsp;└─ 42 days (DataItem) | `Tuesday 13 October 2026, week 42` (today adds `, today`; without week numbers, no `, week 42`) | GridItem, TableItem, SelectionItem |

Continuous weeks have one grid too, with 10 rows and 70 days. Its strip is one Text element
for each month, named like `November 2026`, before the first week of that month; the days'
names are unchanged, so no date is read twice.

Side by side there are three titles, then the two buttons, then three grids, one per month
and named after it. Stacked months have the one month title and also three grids named
after their months:

| | One month | Stacked and side by side |
| --- | --- | --- |
| Days of a grid | 42, including the neighbouring months' | Its month's alone |
| Row count | 6 | The rows on screen that hold a day of the month: stacked, those listed above; side by side, 4 to 6 |
| Cells without a day | None | Before the first day and after the last; the grid returns no element for them, and a hit there is the grid |
| Week header | Before each row, named by the row's week | The same, for rows that hold a day of the month; a week that spans two months has one in each grid |
| Column headers | Above the grid | Stacked, every grid's are the one row at the top |
| Selection | One day, required | Only the grid that holds the selected day has a selection, and requires one; that grid alone is keyboard focusable |
| Title and grid identity | The same elements whatever month they show | Each grid, and side by side each title, is identified by its month; a held one for a month no longer on screen is not available |

The window, the month title and both month buttons come before the grid. After it come
**Today**, the selected day, **Copy** and the copy status, so the buttons are in the order
of Tab. [Hidden parts](#layout) are not listed; the copy status stays, because it says how
Ctrl+C went. Keyboard focus is reported on the focused button or, for the grid, on
the selected day. A day or week header is identified by its date, so another month is made
of other elements; days past the supported range are disabled. With week numbers hidden,
the table has no row headers, and a week header that a client still holds is no longer
available.

One change raises one announcement:

| Change | Events |
| --- | --- |
| Tab, or a press on another control | Focus changed |
| Another day on the grid, in this month or another | Focus changed and ElementSelected, both on the day |
| Another month while a button has the keyboard | LiveRegionChanged on the month title, side by side that of the selected day's month |
| Another day of the same month while a button has the keyboard | ElementSelected |
| A copy, successful or not, each time | LiveRegionChanged on the copy status |
| Parts hidden or shown while open | StructureChanged on the window, also on the grid for week numbers, and focus changed if the focused part went |

The wheel raises the same events. Another month also raises StructureChanged on the grid.
Where there are several grids, the months moving raises StructureChanged on the window, and
also on a grid that stays with other rows; so does a change of view. Hiding week numbers
also raises it on each grid. A client's Invoke raises
Invoked. Events are raised only while `UiaClientsAreListening`, and the provider is
created only when a client asks or listens, so without one there is no extra work. Calls
arrive on other threads: they read a copy of the pop-up's state, and Invoke, Select and
SetFocus are posted to the window, so they take effect after the call returns. Invoke
itself leaves the focus alone, but clients call SetFocus first by default
(`IUIAutomation2::AutoSetFocus`). Before the
window is destroyed the provider is disconnected; later calls return
`UIA_E_ELEMENTNOTAVAILABLE`.

The window, its class and its Direct2D surface exist only while it is open, and it
has no timer. Its colors are one set (`CalendarColors`): the two system colors under
high contrast, otherwise those of the chosen theme, or with *Follow the clock* (the
default) the light or dark set that matches the clock's text, including *Match taskbar*.
With a custom clock background, *Follow the clock* goes by that background: the set for
black text on a light one, the set for white text on a dark one, whatever text color is
chosen.

### Themes

The [theme format](../calendar-themes.md) is described for users. In the code
(`clock-windows::calendar::themes`):

| Case | What happens |
| --- | --- |
| *Follow the clock*, or high contrast | No theme file or folder is read |
| A theme file is chosen | It is read once when the calendar opens; a change shows at the next opening |
| Another theme is applied while the calendar is open | The open calendar is redrawn with it |
| The file is missing or invalid | The calendar follows the clock; the log says why, without a name or path |

Theme files are untrusted: size, number of files and name lengths are capped, only
regular files directly in the folder are opened, never through a link, and the saved
choice is one checked file name, so it cannot point anywhere else. There is no folder
watcher, polling or timer.

The development example `calendar_popup` in `clock-app` opens the window without the
clock, for desktop tests; its flags, including those for the theme and the layout, are
listed at the top of the source.
`scripts/test-rust-calendar.ps1` drives it in CI with keys, clicks and a UI Automation
client.

## The clock's UI Automation provider

* One element per visible clock window (`accessibility.rs`, `IRawElementProviderSimple` +
  `IInvokeProvider`, server-side, host provider from the HWND). The Windows-clock
  cover used when the custom clock is elsewhere is not a second clock element. A second
  clock is one.
* **Name** = displayed text in reading order (`"12:34, 14/10/2026"`, trimmed, at most 256
  characters). **ControlType** = Button. **AutomationId** = `ElevenClock-rs.Clock`. Not keyboard focusable.
* **Help text** says what the chosen action does: "Opens the Windows calendar and
  notifications", "Opens the ElevenClock calendar" or "Opens the program or document
  chosen in Settings" (never the path).
* **Pattern choice: Invoke only.** There is no Value pattern (a second copy of the same
  text) and **no UIA event is ever raised**, so a per-second format cannot produce a
  stream of announcements; a screen reader reads the current text on demand.
* UIA calls the provider on its own thread. The provider holds only a mutex-guarded
  string, an atomic liveness flag and a window id; `Invoke` posts an interaction to the
  UI thread and returns. After `UiaDisconnectProvider` (called before the window is
  destroyed) every method returns `UIA_E_ELEMENTNOTAVAILABLE`.
* A hidden overlay (paused, fullscreen, fault, Explorer loss) is not in the UIA tree, so
  Explorer's own clock element is the only one a screen reader sees.

## Keyboard access

The overlay is non-activating, so it cannot be tabbed to. Keyboard users reach Settings,
Pause/Resume and Exit through the **notification-area icon** (registered with
`NOTIFYICON_VERSION_4`; keyboard activation and the context-menu key open the same menu),
and through Start-menu relaunch for Settings. The Win32 popup menu provides arrow keys,
Enter and Escape and native UIA/MSAA exposure.

## Notification after an update

For an update [worth one](settings.md#whats-new-after-an-update), the tray icon shows one
notification: “ElevenClock-rs was updated to X.Y.Z” and “Click to see what's new.” It
takes no focus and is sent with `NIIF_RESPECT_QUIET_TIME`; whether and when it appears is
up to Windows. A click opens the page. Windows shows one notification at a time, so a
click belongs to the one shown last: a later update or problem notification takes over.

It is offered once a clock is visible and the icon is registered, so also after a start
while Explorer is still loading, and not while the session is locked, a screen saver runs
or another user is active (`SHQueryUserNotificationState`, which also covers a session
locked before the app started). Nothing is scheduled for it: it is checked after the
messages the loop handles anyway. A paused or never verified clock gets no notification in
that run, and neither does a missing icon; the menu item and the banner remain.

Once shown it is recorded and not repeated, also if the save fails (then for this run).
The machine policy `DisableWhatsNewNotification` under
`HKLM\Software\Policies\ElevenClock-rs` turns it off, with the
[value rules](../adr/0003-update-checks.md#machine-policy) of `DisableUpdateChecks`: a
missing value or a `REG_DWORD` of 0 allows it, anything else or an unreadable value turns
it off. Only the notification is affected, and nothing is recorded, so removing the policy
lets it appear. `DisableUpdateChecks` has no effect on it.

## Explorer restart

`Runtime` calls `Platform::restore_tray` once at start and from `check_shell`, the single
existing path run for `TaskbarCreated` and for a changed Explorer PID/creation time. There
is no timer or retry of its own. If Explorer is not ready, `Shell_NotifyIconW(NIM_ADD)`
fails quietly and the `TaskbarCreated` broadcast that follows tries again; a repeated
restore uses `NIM_MODIFY` and never stacks a second icon.

## Hooks for Settings, Support and UI tests

* **Settings:** the menu's Settings item calls `Platform::open_settings`, which sets
  the loop's existing `SHOW_SETTINGS` flag; `pump` then calls
  `SettingsWindow::show_or_focus` after the current input. `WM_SHOW_SETTINGS` (second launch) uses the same flag.
* **Support:** `Runtime::diagnostics()` carries `paused` and, per taskbar,
  `Reason::ActionFailed(reason)` with the exact `SendInput` failure text.
* **UI tests:** `AutomationId == "ElevenClock.Clock"`; overlay class
  `ElevenClock.Overlay`; tray icon id 1 on the host window class `ElevenClock-rs.Runtime.Host`;
  menu item ids 1..5.

## Known limitations

* The menu is modal: while it is open the overlay clock does not repaint (timers queue
  and run when it closes).
* Narrator may see both the overlay element and Explorer's own clock element while the
  overlay is shown; not de-duplicated without modifying Explorer.
* A UIA client that invokes the element cannot learn that the later calendar action
  failed (the call returns once queued); the failure is visible in diagnostics.
* Menu strings are fixed English.
* Pause is deliberately not persisted.
* A clock moved off the taskbar still follows it: it is hidden on fullscreen, while an auto-hidden taskbar is out of sight, and with an
  unverified Windows clock. At the top of the screen it can cover the caption buttons of
  a maximized window.
* A pinned clock is behind other windows, so it is only seen and clicked where the
  desktop shows. After **Show desktop** it can stay behind the desktop until it is
  anchored again.
* Left-of-taskbar placement occupies the left edge of the bottom taskbar. On a
  left-aligned Windows taskbar that edge can include Start; a click there runs
  the configured clock action. Discovery still fail-closes the Windows clock
  candidate.
