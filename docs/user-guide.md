# User guide

For everyone who uses ElevenClock-rs. It shows your own date and time on the Windows 11
taskbar, on top of the Windows clock. The Windows clock is not changed, so it is back as
soon as you exit.

## What you need

A PC with Windows 11 on an x64 processor. You do not need administrator rights.

Windows 10, PCs with an ARM processor, Windows Insider builds and taskbar replacements
such as ExplorerPatcher or StartAllBack are not supported. A taskbar at the top or side of
the screen has not been tested yet. See the other
[known limitations](tested-configurations.md#not-checked-or-known-limitations).

## Install

1. Download `ElevenClock-rs-…-x64-setup.exe` from the
   [latest release](https://github.com/tjorim/ElevenClock-rs/releases/latest).
2. Run it. It installs for your account only. Because the download is not code-signed,
   Windows may say **Windows protected your PC**. Choose **More info**, then
   **Run anyway**.
3. Open **ElevenClock-rs** from the Start menu. Your clock appears, and the
   **Settings** window opens.

Did you use the original ElevenClock? Quit it first, and switch it off in Windows
**Settings > Apps > Startup**. Both apps draw over the same clock.
[Moving from ElevenClock](migration.md) explains what changed, and which features of the
original are not in this app.

**Does your organization provide the app?** Use the shortcut that you were given. Do not
install it yourself as well.

### Use the portable ZIP

If your browser or your organization blocks the installer, download
`ElevenClock-rs-…-x64-portable.zip` from the same release. Right-click it, choose
**Extract All**, and pick a folder of your own, such as one under **Documents**. Then open
`elevenclock-rs.exe` in the `ElevenClock-rs` folder.

### Start with Windows

The clock does not start by itself after a restart until you turn that on. In
**Settings > Startup**, select **Start ElevenClock-rs when I sign in to Windows**.

## Open Settings

Right-click your clock and choose **Settings**. You can also open **ElevenClock-rs** from
the Start menu again, or right-click its icon at the right of the taskbar (look behind the
**^** arrow).

Choose **Apply** or **OK** to use your changes. **Cancel** discards them.
**Reset to defaults** puts the standard settings back, and they too take effect when you
choose **Apply** or **OK**. Closing the window leaves your clock running.

## Set the format

The format says what your clock shows.

1. On the **Date and time** page, choose a **Preset**, for example *ISO week date*, which
   shows `2642.2` for Tuesday of week 42 in 2026.
2. Or type your own under **Format**. `%H:%M` is the hour and minute. Press **Enter** for a
   second line. The **Tokens** box lists what you can use.
3. Check the **Preview**, then choose **Apply**.

A format that has a mistake, or that does not fit the taskbar, is explained below the
field and is not used. [Format strings](../crates/clock-core/FORMAT.md) lists every token.

On the website you can also
[design your clock](https://tjorim.github.io/ElevenClock-rs/design/) with pieces that you
drag into order, and try the calendar and its colors.

## Place the clock

The **Position** page puts the clock:

- on the left of the taskbar, or a second clock there as well;
- at the top or bottom of the screen, and if you like pinned to the desktop, behind your
  windows;
- a little to the left or right, up or down, or wider.

When your clock is not where the Windows clock is, the Windows clock stays visible. Turn on
**Cover the Windows clock** to hide it under a blank cover. **Cover the notification
area** lets the clock also cover the icons next to it; a click there opens your
notifications.

To show the clock on every screen, choose **All displays** on the **Appearance** page.

## Change the look

On the **Appearance** page you can set the font, its largest size (6 to 24 pt), bold, italic and the
alignment.

The clock takes the color of your taskbar, with black or white text. For colors of your
own, select **Custom color…** or **Custom background…**. Windows high contrast themes
ignore them.

## Use the calendar

A left click on the clock opens the Windows calendar and your notifications.

ElevenClock-rs also has its own calendar, with ISO week numbers. To use it, go to the
**Interaction** page and select
**Open the ElevenClock calendar, with ISO week numbers**. A click then no longer opens
your notifications. Press **Win+N** for those.

In the calendar:

- Select a day to see it in your own format. **Copy**, or **Ctrl+C**, copies it. Lines
  that show a time are left out; if nothing is left, you get the ISO week date.
- Turn the mouse wheel, or use the arrow buttons, to change the month.
- Press **Today**, or **T**, to go back to today. **Esc** closes the calendar.

On the same page you can choose:

- **View**: one month, continuous weeks, or three months stacked or side by side. If your
  screen has no room, you see one month.
- **Spacing**: compact, comfortable or large. Large also has larger text.
- Whether to show the week numbers, the **Today** button and the selected day with
  **Copy**. The keys keep working without them.
- **Calendar theme**: follow Windows, a built-in theme, or
  [your own colors](calendar-themes.md).

The same page can make a click open a program or document instead.

## Share your clock

A share link holds your format and the largest font size. It does not hold anything else,
but remember that any text of your own in the format goes with it. A link can hold a
format of one or two lines.

**To share:** on the **Templates** page, choose **Copy share link** and send the link.
**Website editor** opens your format on the website.

**To use a link:**

1. Open the link, and on the web page choose **Open in ElevenClock-rs**. Or paste the link
   into **Template link** on the **Templates** page.
2. Choose **Review template**. Your clock does not change yet.
3. Choose **Apply** when it looks right.

If **Open in ElevenClock-rs** does nothing, choose **Enable template links** on the
**Templates** page once. The portable version needs this, and again after you move its
folder.

To keep a format for later, type a name under **Preset name** on the same page and choose
**Save current draft**. **Load** brings it back.

## Updates

After an update with something new, Settings and the clock's menu offer **What's new**.
You can also read [What's new](whats-new.md) here.

ElevenClock-rs never installs an update by itself. The **Support** page shows your version.
Choose **Check now** to look for a newer one, or select
**Check for updates automatically** to be told about it. This is off at first. Your
organization can turn these checks off; the page then says so.

- **Installer:** download the new setup file and run it. It asks before it closes the
  clock, and starts it again. Changes that you have not applied are lost.
- **Portable:** exit the clock, and replace `elevenclock-rs.exe` with the one from the new
  ZIP.
- **Provided by your organization:** there is nothing to check. An update arrives the next
  time you sign in, if the clock starts with Windows, or start it with your organization's
  shortcut.

Your settings are kept.

## When something is wrong

Start on the **Support** page. **Status** says whether your clock is showing, and if not,
why and what to do.

| Problem | What to do |
| --- | --- |
| You see the Windows clock instead of yours | Read **Status**. Is it paused? Right-click the icon on the taskbar and choose **Resume clock replacement**. Otherwise choose **Refresh status**, or **Check taskbars again** in that menu |
| The text does not fit | Use a shorter format or a smaller size |
| Your clock is gone after a restart | Turn on [Start with Windows](#start-with-windows), also if the **Startup** page says that Windows has it turned off. If you moved the portable folder, choose **Repair startup entry** there |
| No clock on your second screen | On the **Appearance** page, choose **All displays** |
| A click no longer shows notifications | You chose the ElevenClock calendar. Press **Win+N** |
| **Couldn't check for updates.** | The check needs a direct internet connection, so it fails behind a proxy. Choose **GitHub Releases** to look in your browser |

While an app is full screen, the clock hides with the taskbar and comes back by itself.

**Still stuck?** On the **Support** page, choose **Copy diagnostics**, then
**Report a problem**, and paste the text into the form on GitHub. The text has no user
name, file paths or window titles, and nothing is sent unless you paste it yourself. If your
organization provides the app, send the text to your IT department instead.

To get the Windows clock back at once, right-click your clock and choose **Exit**, or
**Pause clock replacement** to keep the app running.

## Uninstall

**Installer:**

1. Exit the clock: choose **Exit ElevenClock-rs** in Settings, or **Exit** in the clock's
   menu.
2. In Windows, go to **Settings > Apps > Installed apps** and uninstall ElevenClock-rs.
   This also stops it from starting with Windows.

**Portable:**

1. On the **Startup** page, turn off startup. On the **Templates** page, choose
   **Disable template links**, if it is shown.
2. Choose **Exit ElevenClock-rs**, and delete the folder.

**Provided by your organization:** ask your IT department to remove it.

Your settings stay on the PC, so they are back if you install again. To remove them too,
delete the folder `%LOCALAPPDATA%\ElevenClock-rs`: paste that
name into the address bar of File Explorer.

**Going back:** for an earlier version of ElevenClock-rs, uninstall and run the earlier
setup file. An older version may not be able to read your newer settings. It then starts
with the standard ones and cannot save. Your settings return with the newer version. To go
back to the original app, see
[Going back](migration.md#going-back).
