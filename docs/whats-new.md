# What's new

The changes in each version that you may notice. For versions before 0.6.0, see the
[releases on GitHub](https://github.com/tjorim/ElevenClock-rs/releases).

## Version 0.6.0

### The clock matches your taskbar

The clock now always takes the color of the taskbar it is on, on every monitor, and follows
when your wallpaper changes. The text is black or white, so that you can read it.

There is no clock theme to choose any more. **If you had chosen Light or Dark, your clock
looks different now.** For a color of your own, set a **Background color** in
**Settings > Appearance**.

### A calendar with ISO week numbers

Click the clock to open a calendar beside it, with the week number in front of every week.
Pick a day to see it in your own clock format, and copy it.

![Calendar with ten continuous weeks and the month names beside them](design/images/calendar/continuous.png)

The Windows calendar stays the default. To switch, choose **Open the ElevenClock calendar**
in **Settings > Interaction**. There you can also set:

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
pin it to the desktop, or add a second clock at the other end of the taskbar. The clock also
works on a taskbar at the top or side of the screen.

A clock on the left of the taskbar no longer covers the Windows clock, unless you turn on
**Cover the Windows clock**. If you already had it on the left, nothing changes.

### Also new

- **Background color**: give the clock its own in **Settings > Appearance**.
- **Formats**: `%-d`, `%-H` and others leave out the leading zero, so 09:05 becomes 9:05.
  `%j` is the day of the year. See [format strings](../crates/clock-core/FORMAT.md).
- **Template links**: **Open in ElevenClock-rs** on the website now works by default in the
  managed version too. The portable version offers to turn it on.
- **Updates**: after an update that is worth knowing about, the app says so and links to
  this page.

### For administrators

- **Going back to 0.5.0**: this version saves its preferences in a newer format (version 14;
  0.5.0 used 10). After going back, the app runs on its defaults and cannot save until 0.6.0
  or later returns. The saved file is left untouched. This also applies when an older build
  is put on the managed share.
- **Shared templates**: 0.5.0 refuses a template that uses one of the new format tokens.
