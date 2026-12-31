# Clock actions, tray and accessibility

What a click, the menu and keys do is pinned by `interaction.rs`, `runtime/tests.rs` and
`calendar.rs`. This page keeps the reasons and what only real Windows shows.

## Clicks and the menu

- A click needs press and release inside the overlay, paired by mouse capture. A second
  activation shortly after is ignored: Win+N toggles the flyout, so a double click would
  open and close it.
- The default action is one `SendInput` batch of **Win+N**, on the UI thread, without COM.
  On tested builds, UI Automation `Invoke` on the native clock returned success without
  opening the flyout, while a deliberate Win+N opened it. UI Automation is therefore not
  used to find or invoke the native clock on a click.
- A configured program or document opens with `ShellExecuteW "open"`. A failed launch
  keeps the overlays, logs a line without the path and shows a tray balloon, held until the
  icon returns if it is missing.
- With "Cover the notification area" on, the overlay owns the clicks on the covered strip
  and sends the same Win+N: `HTTRANSPARENT` fallthrough proved unreliable on the field
  shell. The tray buttons under the strip cannot be clicked; Show Desktop is never covered.
- When the clock is elsewhere and the Windows clock is covered, a click on the cover acts
  like the clock. With covering off, it reaches Windows.
- Windows can send two events for one gesture on the tray icon, so a menu that just closed
  is not reopened.
- While the menu is open it is modal and the overlay clock does not repaint. Menu strings
  are fixed English.
- Pause is session only, deliberately not persisted.
- The tray icon is restored from the same path that handles an Explorer restart, without a
  timer of its own. While Explorer is not ready, adding it fails quietly and
  `TaskbarCreated` tries again.
- A program that contains the clock can leave the tray icon out (`runtime::native::RunOptions`),
  because two icons for one program confuse. It then also takes over the notifications.

There is deliberately no synthetic mouse relay or shell injection.

## Tooltip

Each clock window, the second clock too, has the plain Windows tooltip control
(`tooltips_class32`). It does the hover delay, leaving and clicks itself, so nothing runs
while the pointer is elsewhere, and it needs no drawing code of the app's own. It follows
the light or dark mode of the taskbar and high contrast.

- The text is written when the control asks for it. A timer runs only while the tooltip is
  on screen, at the pace of the tooltip format: once a minute, or every second with seconds.
  A `%{` part shows the [second time zone](settings.md#second-time-zone) of the clock.
- It closes after ten seconds and comes back once the pointer has left and returned: the
  control polls the pointer for as long as it is up. With seconds it stays, because each
  new text starts the ten seconds again.
- It is above the clock, or beside it where there is no room, placed like the calendar.
- A click, the menu and the calendar make it go away, and it stays away while the calendar
  is open. A hidden or paused clock has none.
- The cover over the Windows clock has none, and neither does the covered notification
  area.
- The tooltip is not an owned window of the clock: that would put it between the stacked
  clock windows.
- Its text is not part of the clock's UI Automation name or help text, so that a screen
  reader does not read it twice.

## ElevenClock calendar

The app's own month pop-up (`clock-windows::calendar`), with ISO week numbers and weeks
that start on Monday, is a click action, not the default.
With it, a left click no longer opens Windows notifications: Win+N does, as does a click on
the covered notification area. It is drawn by the app
([why](../decisions.md#drawing-without-a-ui-library)).

### Focus, failure and lifetime

[Why](../decisions.md#the-calendars-focus-failure-and-lifetime) it behaves like this:

- It asks for the focus when it opens, and the keyboard starts on today. It closes on
  Escape, a click elsewhere or a second click on the clock. The clock does not take the
  focus, so that second click is handled by itself and must not close and reopen it.
- Closing with Escape or the clock gives the focus back to the window that had it. After a
  click elsewhere it stays where the user put it.
- If Windows refuses it the focus, it stays open without the keyboard. The mouse works, and
  a click on it gives it the keyboard. Until then it is never deactivated, so a click
  elsewhere does not close it. Windows gives the focus to the process with the last input,
  so a click on the clock works, but a screen reader's Invoke, which comes from another
  process, may be refused.
- Whatever hides or moves the clock closes the pop-up; an auto-hidden taskbar sliding away
  does not.
- If it cannot be created or drawn when it opens, it logs one line, keeps the clock and
  opens the Windows calendar. If it stops drawing later, it logs that and closes.
- The window, its class and its Direct2D surface exist only while it is open, and it has no
  timer or thread: it is redrawn by the wake-ups of the clock that exist anyway.
- Input that is already waiting is taken before a frame is drawn, because drawing can be
  slow, as in a large window. While more input keeps coming, a frame waits 33 ms at
  most. So one frame can show several changes, but a screen reader is told of each.

### Performance limits

A change to the calendar is compared against these, with the
[measured evidence](../contributing.md#performance-and-resource-guards) procedure. CI
records the opening time but does not judge it: hosted runners are too noisy.

- It opens in under 50 ms from the click, on a real PC. A test program that opens it took 13
  to 17 ms on a laptop; the click itself is not yet measured.
- It uses no CPU while it is open and idle.
- It adds nothing to the clock's memory until it is first opened.
- Memory does not keep growing over repeated openings. Some stays in use after the first.

### Layout

Settings offers the spacing, the view, the week numbers, the Today button and the selected
day with Copy. The saved choices are wishes: what does not fit beside the clock is replaced
when the pop-up opens or Settings are applied, and the saved choice does not change. Hidden
parts are not drawn, clickable, reachable by Tab or in the UI Automation tree, but their
keys (**T**, **Ctrl+C**) still work.

### Views

One month, continuous weeks (ten weeks with a strip of month names), three months stacked
(ten rows) and three months side by side. A view gives way before the spacing does: large
spacing without room for a large tall view shows one large month. The tall views keep their
height while the month changes. The stacked and side-by-side views leave the days of other
months blank, so that each date is on screen once.

### Keys and copy

The date keys act only while the grid has the keyboard, as in the
[ARIA date-grid pattern](https://www.w3.org/WAI/ARIA/apg/patterns/dialog-modal/examples/datepicker-dialog/);
T, Ctrl+C and Escape belong to the window. Holding Ctrl+C copies once.

The month buttons and the wheel only browse: the selected day stays where it is, also off
the screen, so that no day of another month looks like today. The date keys select the day
they lead to, and start from the same day of the month on screen.

Each notch of a mouse wheel is a month. A touchpad sends small parts and keeps sending them
after the fingers have left it, so there a whole swipe is one month: the rest is dropped
until it pauses, turns back or clearly speeds up again, which is the next swipe.

Only **Copy** and Ctrl+C copy; selecting a day never does. The copy shares the clipboard
code of [Copy diagnostics](diagnostics.md#copy-diagnostics-and-the-clipboard).

### Website preview

The website's designer draws the calendar again in HTML. Its dates are tested against the
app's (`calendar_vectors.rs` writes the vectors that the site tests read). Its sizes are a
copy, as are colors and input rules: change them by hand, the sizes also in
`scripts/calendar-dates.test.mjs`. It differs on purpose: the browser draws the text, it
never closes, a view that does not fit is scaled or scrolls, *Follow Windows* goes by the
preview taskbar, and the wheel is left to the page when a scroll only passes over.

### Screen reader

The pop-up has its own UI Automation provider, apart from the clock's: a grid with rows,
columns, headers and one selected day, each day named by its full date and ISO week.
`calendar/tree.rs` says what there is and when it is announced, `calendar/provider.rs`
serves it. Nobody has listened to it with Narrator yet.

- Day and month names are those of the clock: English, or those of the Windows regional
  format ([format strings](../../crates/clock-core/FORMAT.md#day-and-month-names)). The
  other words are English. Screen readers get the full names; the weekday heads show
  Windows' shortest ones, and a month heading that is too long is cut.
- One change raises one announcement, and no date is
  read twice.
- Events are raised only while `UiaClientsAreListening`, and the provider is created only
  when a client asks or listens, so without one there is no extra work.
- Calls arrive on other threads: they read a copy of the pop-up's state. Invoke, Select and
  SetFocus are posted to the window, so they take effect after the call returns. Invoke
  leaves the focus alone, but clients call SetFocus first by default
  (`IUIAutomation2::AutoSetFocus`).
- The provider is disconnected before the window is destroyed.

### Themes

The [theme format](../calendar-themes.md) is described for users. A theme file is read when
the calendar opens, and there is no folder watcher, polling or timer. Under high contrast,
or with *Follow Windows*, no file is read. **Theme files are untrusted**: size, count and
name lengths are capped, only regular files directly in the folder are opened, never
through a link, and the saved choice is one checked file name. A missing or invalid file
makes the calendar follow Windows; the log says why, without a name or path.

The `calendar_popup` example in `clock-app` opens the window without the clock, for desktop
tests; its flags are listed at the top of the source.

## The clock's UI Automation provider

Each visible clock window is one button element named by its text, with a help text that
says what a click does and never names a path (`accessibility.rs`).

- **Invoke is the only pattern and no UIA event is ever raised**, so a per-second format
  cannot produce a stream of announcements; a screen reader reads the text on demand.
- UIA calls on its own thread. The provider holds only a mutex-guarded string, an atomic
  liveness flag and a window id; `Invoke` posts to the UI thread and returns, so a client
  cannot learn that the calendar action then failed.
- A hidden overlay is not in the tree, and neither is the cover over the Windows clock.
- Narrator may see both this element and Explorer's own clock while the overlay is shown.

The overlay is non-activating and cannot be tabbed to. Keyboard users reach Settings,
Pause/Resume and Exit through the notification-area icon (`NOTIFYICON_VERSION_4`), and
Settings by starting the app again.

## Notification after an update

For an update [worth one](settings.md#whats-new-after-an-update), the tray icon shows one
notification. It takes no focus and is sent with `NIIF_RESPECT_QUIET_TIME`; whether and
when it appears is up to Windows. A click opens the page. Windows shows one notification at
a time, so a click belongs to the one shown last.

It is offered once a clock is visible and the icon is registered, and not while the session
is locked, a screen saver runs or another user is active
(`SHQueryUserNotificationState`, which also covers a session locked before the app
started). Nothing is scheduled for it. Without a visible clock or icon in a run there is no
notification; the menu item and banner remain. Once shown it is not repeated.

The [machine policy](../privacy.md#machine-policy) `DisableWhatsNewNotification` turns it
off. Nothing is recorded then, so removing the policy lets it appear.

## Known limits of placement

- A clock moved off the taskbar still follows it: it is hidden on fullscreen, while an
  auto-hidden taskbar is out of sight, and with an unverified Windows clock. At the top of
  the screen it can cover the caption buttons of a maximized window.
- A pinned clock is behind other windows, so it is only seen and clicked where the desktop
  shows. After **Show desktop** it can stay behind the desktop until it is anchored again.
- Left-of-taskbar placement uses the left edge of the bottom taskbar. On a left-aligned
  Windows taskbar that edge can include Start; a click there runs the clock action.
