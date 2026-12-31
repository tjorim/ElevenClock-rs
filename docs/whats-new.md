# What's new

The changes in each version that you may notice. For versions before 0.6.0, see the
[releases on GitHub](https://github.com/tjorim/ElevenClock-rs/releases).

## Version 0.7.0

### A lighter clock

The clock, calendar and Settings now draw without loading the graphics driver. On some
PCs this uses less memory and opens the calendar and Settings faster the first time.
Scrolling in Settings can use more CPU.

- **Scrolling**: the calendar and Settings keep up better with fast turns of the mouse wheel.
- **Full-screen apps**: the clock hides and returns sooner when you enter or leave full screen.
- **While Windows is locked**: the clock pauses its regular updates.

### For administrators

- **Managed copies start faster at sign-in on a slow link**: `SHA256SUMS.txt` in the managed
  ZIP now lists the launcher too, so it is read from the share only when it changed. A
  launcher that does not match its line is not installed, so replace the list together with
  the other files; see [the central location](managed-deployment.md#layout).

## Version 0.6.0

### A new Settings window

Settings has one page each for **Clock**, **Position**, **Calendar**, **General** and
**Support**, with a preview of your clock above them. It follows the light or dark mode of
Windows.

![The new Settings window on the Clock page, with a preview of the clock above the format and look settings](design/images/settings/clock.png)

### The clock matches your taskbar

The clock now always takes the color of the taskbar it is on, on every monitor, and follows
when your wallpaper changes. The text is black or white, so that you can read it.

There is no clock theme to choose any more. **If you had chosen Light or Dark, your clock
looks different now.** For a color of your own, turn on **Custom background** in
**Settings > Clock**.

### A calendar with ISO week numbers

Click the clock to open a calendar beside it, with the week number in front of every week.
Pick a day to see it in your own clock format, and copy it.

![Calendar with ten continuous weeks and the month names beside them](design/images/calendar/continuous.png)

The Windows calendar stays the default. To switch, go to **Settings > Calendar** and set
**When you click the clock** to **ElevenClock calendar**. There you can also set:

- **View**: one month, continuous weeks, or three months stacked or side by side.
- **Spacing**: compact, comfortable or large, with larger text.
- **Parts**: hide the week numbers, the **Today** button or the selected day.
- **Theme**: follow the light or dark mode of Windows, or pick Harbor, Paper, Forest or Plum. You can also make your
  own.

It works with the mouse, the wheel and the keyboard, and with screen readers.

### Design your clock

The website has one page to [design your clock](https://tjorim.github.io/ElevenClock-rs/design/):
the format, the calendar's views and spacing, and your own colors, with a live preview.

A share link can now take the calendar along: choose **Include the calendar**, on the page or
beside **Copy share link** in Settings. Before you review a link, Settings lists what it would
change. Version 0.5.0 cannot open a link with a calendar.

### More places for the clock

The new **Settings > Position** page can put the clock at the top or bottom of the screen,
pin it to the desktop, or add a second clock at the other end of the taskbar. The clock can
also go on a taskbar at the top or side of the screen, but that has not been tested yet.

A clock on the left of the taskbar no longer covers the Windows clock, unless you turn on
**Cover the Windows clock**. If you already had it on the left, nothing changes.

### Day and month names in your language

Turn on **Use day and month names from Windows** in **Settings > Clock**, and the clock and
the ElevenClock calendar show the days and months of your regional format. The switch is
off until you turn it on, and the app itself stays in English.

### A second time zone

Your clock can show the time somewhere else beside your own, such as `09:05 / NYC 03:05`.
Put `%{` and `%}` around that part of your format and choose the zone in
**Settings > Clock**. Daylight saving is applied for both places.

### A tooltip with the full date

Point at the clock to see the full date. You can change what the tooltip says, or turn it
off, in **Settings > Clock**; the preview there shows it while you edit it.

![The tooltip with the full date above the clock at the right end of the taskbar](design/images/taskbar/tooltip.png)

### Also new

- **Custom background**: give the clock its own color in **Settings > Clock**.
- **Formats**: `%-d`, `%-H` and others leave out the leading zero, so 09:05 becomes 9:05.
  `%j` is the day of the year. See [format strings](../crates/clock-core/FORMAT.md).
- **The date in one click**: the preset **Time + ISO week date + date** and the **Date** button
  on the Clock page add a date such as 13/10/2026. The format box grows with its lines.
- **Longer formats**: a share link and the website editor now take a format of more than two
  lines. Version 0.5.0 cannot open such a link.
- **Template links**: **Open in ElevenClock-rs** on the website now works by default in the
  managed version too. The portable version offers to turn it on.
- **User guide**: a button in **Settings > Support** opens the guide in your browser.
- **Updates**: after an update that is worth knowing about, the app says so and links to
  this page.

### For administrators

- **Going back to 0.5.0**: this version saves its preferences in a newer format (version 14;
  0.5.0 used 10). After going back, the app runs on its defaults and cannot save until 0.6.0
  or later returns. The saved file is left untouched. This also applies when an older build
  is put on the managed share.
- **After an update**: users get one Windows notification that links to this page. The policy
  `DisableWhatsNewNotification` turns it off; see
  [what users see after an update](installer-deployment.md#what-users-see-after-an-update).
- **Shared templates**: 0.5.0 refuses a template that uses one of the new format tokens or
  has more than two lines. If one of your saved clocks holds such a format, 0.5.0 shows none of
  your saved clocks; the file is kept.
