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

There is deliberately no synthetic mouse relay or shell injection.

## ElevenClock calendar

The app's own month pop-up (`clock-windows::calendar`) is a click action, not the default
([ADR 0006](../decisions.md#adr-0006-and-adr-0007-calendar-and-settings-drawn-by-the-app)). With it, a left click no longer opens Windows
notifications: Win+N does, as does a click on the covered notification area.

Whatever hides or moves the clock closes the pop-up; an auto-hidden taskbar sliding away
does not. If it cannot be created or drawn, the Windows calendar opens instead and the
overlays stay. When it closes while it has the focus, the focus returns to the window that
had it before; after a click elsewhere it stays there. If Windows refuses it the focus, it
stays open without the keyboard until it is clicked.

The window, its class and its Direct2D surface exist only while it is open, and it has no
timer: it is redrawn by the existing clock and signal wake-ups.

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

Only **Copy** and Ctrl+C copy; selecting a day never does. The copy shares the clipboard
code of [Copy diagnostics](diagnostics.md#copy-diagnostics-and-the-clipboard).

### Focus, failure and limits

- The overlay never activates, so the pop-up asks for the foreground and focus starts on
  today. It closes on Escape, a click elsewhere or a second click on the clock. That second
  click is handled on purpose, because the overlay does not activate, and must not close and
  reopen the pop-up.
- Never force the foreground with synthetic input or attached input queues: that works
  around the rule that protects what the user is typing in. Microsoft's
  [`SetForegroundWindow` rules](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setforegroundwindow)
  favor the process that received the last input, so a screen reader's Invoke, which comes
  from another process, may be refused. Without the focus there is no deactivation either,
  so only a second click on the clock closes the pop-up until it has been clicked.
- A pop-up that cannot be opened does not block the Windows clock, so it must not hide the
  overlays as a failed calendar action does. One log line, then the Windows calendar; if
  that fails too, the usual response to a failed action applies. A pop-up that stops
  drawing later is logged and closed.
- Releasing the window does not return all memory, and that is accepted. The limit is no
  growth over repeated openings.
- Limits for changes to the calendar: it opens within 50 ms of the click on a real PC, uses
  no CPU while open and idle, adds nothing to the clock's memory until first opened and does
  not grow. No PC has been measured. A release build on hosted virtual machines needed about
  32 ms once it had been open before, and 50 to 130 ms the first time. Compare with the
  [measured evidence](../contributing.md#performance-and-resource-guards) procedure; CI
  runners are too noisy to enforce times.

### Website preview

The website's designer draws the calendar again in HTML. Its dates are tested against the
app's (`calendar_vectors.rs` writes the vectors that the site tests read). Its sizes are a
copy, as are colors and input rules: change them by hand, the sizes also in
`scripts/calendar-dates.test.mjs`. It differs on purpose: the browser draws the text, it
never closes, a view that does not fit is scaled or scrolls, *Follow Windows* goes by the
preview taskbar, and the wheel is left to the page when a scroll only passes over.

### Screen reader

The pop-up has its own UI Automation provider: `calendar/tree.rs` says what there is and
when it is announced, `calendar/provider.rs` serves it. Nobody has listened to it with
Narrator yet.

- Names are English, like the clock. One change raises one announcement, and no date is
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
