# User guide

For everyone who uses ElevenClock-rs. It shows your own date and time on the Windows 11
taskbar, on top of the Windows clock. The Windows clock is not changed, so it is back as
soon as you exit.

![The right end of the taskbar, with the clock showing the time above the ISO week date](design/images/taskbar/taskbar.png)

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

The clock does not start by itself after a restart until you turn that on. In Settings,
open the **General** page and turn on **Start with Windows**.

## Open Settings

Right-click your clock and choose **Settings**. You can also open **ElevenClock-rs** from
the Start menu again, or right-click its icon at the right of the taskbar (look behind the
**^** arrow).

![The Settings window on the Clock page: the page list on the left, a preview of the clock on a taskbar above the format and look settings](design/images/settings/clock.png)

The list on the left has five pages: **Clock**, **Position**, **Calendar**, **General** and
**Support**. On the first three, a preview above the settings shows your clock as it will look.

Choose **Apply** or **OK** to use your changes. **Cancel** discards them.
**Reset to defaults** puts the standard settings back, and they too take effect when you
choose **Apply** or **OK**. Closing the window leaves your clock running.
**Exit ElevenClock-rs**, below the page list, stops it.

### Use the keyboard

- **Tab** and **Shift+Tab** move from one setting to the next.
- **Ctrl+Tab** and **Ctrl+Shift+Tab** change the page.
- Press **Alt** with the underlined letter of a setting to go to it.
- **Enter** presses the button or opens the list that you are on; elsewhere it is **OK**.
  In the **Format** box it starts a new line.
- **Esc** is **Cancel**.

## Set the format

The format says what your clock shows. It is on the **Clock** page.

1. Under **Start from a preset**, pick one, for example *ISO week date*, which shows
   `2642.2` for Tuesday of week 42 in 2026.
2. Or type your own under **Format**. `%H:%M` is the hour and minute. Press **Enter** for a
   new line. The **Insert** buttons add a part for you, and **Date** adds a date such as
   `13/10/2026` on a line of its own; **More…** lists all the parts.
3. Check the preview, then choose **Apply**.

A format that has a mistake, or that does not fit the taskbar, is explained below the
box and is not used. [Format strings](../crates/clock-core/FORMAT.md) lists every part.

On the website you can also
[design your clock](https://tjorim.github.io/ElevenClock-rs/design/) with pieces that you
drag into order, and try the calendar and its colors.

Day and month names are in English. For those of your Windows regional format, turn on
**Use day and month names from Windows**, below the format. The clock, the preview, the
tooltip and the ElevenClock calendar then use them, also in what you copy from the calendar.
The rest of the app stays in English. The switch is there only when something shows such
names: your format or your tooltip format has a day or month name or AM/PM, or a click
opens the ElevenClock calendar.

## Show a second time zone

Your clock can show the time somewhere else beside your own, such as `09:05 / NYC 03:05`.

1. On the **Clock** page, put `%{` and `%}` around the part for the other place, for
   example `%H:%M / NYC %{%H:%M%}`. **More…**, *Time in a second time zone*, adds such a
   part for you.
2. Choose the zone under **Second time zone**, which appears below the format. You can type
   the name of a city in the list.
3. Check the preview, then choose **Apply**.

Write your own name for the place, such as `NYC`, outside the marks. Dates and names work
inside them too. Daylight saving is applied for both places. The tooltip can have such a
part as well, and shows the same zone.

If Settings says that this PC does not have the saved time zone, the clock shows `--:--`
for it until you choose another one.

## The tooltip

Point at your clock and a tooltip shows the full date, such as *Tuesday 13 October 2026*.

![The tooltip with the full date above the clock at the right end of the taskbar](design/images/taskbar/tooltip.png)

In Settings, on the **Clock** page, you can change what it says under **Tooltip format**.
Write it like the format above; press **Enter** for a second line. While you edit it, the
preview shows the tooltip above the clock. To have no tooltip, turn off **Show a tooltip**.
A share link does not change the tooltip.

## Change the look

Below the format, under **Look**, you can set the **Font family** and the largest font size
(6 to 24), **Bold**, **Italic** and the **Alignment**.

The clock takes the color of your taskbar, with black or white text. For colors of your
own, turn on **Custom text color** or **Custom background**, and pick the color. Windows
high contrast themes ignore them.

To keep a clock for later, type a name under **Save this clock as** and choose **Save**.
It keeps the format and font size. To bring it back, pick its name under
**Start from a preset**.

## Place the clock

![The Position page, with a second clock at the other end of the taskbar in the preview](design/images/settings/position.png)

On the **Position** page:

- **Displays**: the primary display only, or all displays.
- **Clock on the left**: the clock goes to the left of the taskbar.
- **Second clock**: one clock at each end of the taskbar.
- **Clock location**: on the taskbar, or at the top or bottom of the screen. With
  **Pin to desktop**, a clock that is off the taskbar stays behind your windows.
- **Extra width**, **Offset** and **Vertical offset**: move the clock a little, or make it
  wider.

When your clock is not where the Windows clock is, the Windows clock stays visible. Turn on
**Cover the Windows clock** to hide it under a blank cover. **Cover the notification
area** lets the clock also cover the icons next to it; a click there opens your
notifications.

## Use the calendar

A left click on the clock opens the Windows calendar and your notifications.

ElevenClock-rs also has its own calendar, with ISO week numbers. To use it, go to the
**Calendar** page and set **When you click the clock** to **ElevenClock calendar**. A click
then no longer opens your notifications. Press **Win+N** for those.

![The ElevenClock calendar open above the clock on the taskbar](design/images/taskbar/calendar.png)

In the calendar:

- Select a day to see it in your own format. **Copy**, or **Ctrl+C**, copies it. Lines
  that show a time are left out; if nothing is left, you get the ISO week date.
- Turn the mouse wheel, swipe on the touchpad or use the arrow buttons to look at another
  month. The day you selected stays selected.
- The arrow keys move to another day, **Page Up** and **Page Down** to another month.
- Press **Today**, or **T**, to go back to today. **Esc** closes the calendar.

![The Calendar page, with the ElevenClock calendar chosen and shown in the preview](design/images/settings/calendar.png)

On the **Calendar** page you can also choose:

- **View**: one month, continuous weeks, or three months stacked or side by side. If your
  screen has no room, you see one month.
- **Spacing**: compact, comfortable or large. Large also has larger text.
- **Theme**: follow Windows, a built-in theme, or [your own colors](calendar-themes.md).
  **Open themes folder** is where those go.
- Whether to show the week numbers, the **Today** button and the selected day with
  **Copy**. The keys keep working without them.

The list **When you click the clock** can also make a click open a program or document.

## Start-up, links and What's new

![The General page: Start with Windows, template links and updates](design/images/settings/general.png)

The **General** page has **Start with Windows**, **Open template links** (see
[Share your clock](#share-your-clock)), **What's new** and the
[update check](#updates). **Start with Windows** and **Open template links** change at
once, without **Apply**.

## Share your clock

A share link holds your format and the largest font size. Any text of your own in the
format goes with it. ElevenClock-rs 0.5.0 cannot open a link with more than two lines.

**To share:** on the **Clock** page, under **Share**, choose **Copy share link** and send
the link. **Website editor** opens your format on the website.

With **Include the calendar**, the link also holds the calendar's view, spacing, parts and
colors. ElevenClock-rs 0.5.0 cannot open such a link.

**To use a link:**

1. Open the link, and on the web page choose **Open in ElevenClock-rs**. Or paste the link
   into **Template link** on the **Clock** page.
2. Read the list of what the link changes, then choose **Review template**. Your clock does
   not change yet.
3. Check the **Clock** page, and the **Calendar** page if the link has a calendar. Then
   choose **Apply**.

If **Open in ElevenClock-rs** does nothing, turn on **Open template links** on the
**General** page. The portable version needs this, and again after you move its folder.

## Updates

After an update with something new, Settings and the clock's menu offer **What's new**.
The **General** page has the same button, and you can also read
[What's new](../CHANGELOG.md) here.

ElevenClock-rs never installs an update by itself. The **Support** page shows your version.
Choose **Check now** there to look for a newer one. To be told about one, turn on
**Check for updates automatically** on the **General** page, then choose **Apply**. This is
off at first. Your organization can turn these checks off; the pages then say so.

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
why and what to do. **User guide** opens this page.

![The Support page: the status of the clock and the diagnostics report](design/images/settings/support.png)

| Problem | What to do |
| --- | --- |
| You see the Windows clock instead of yours | Read **Status**. Is it paused? Right-click the icon on the taskbar and choose **Resume clock replacement**. Otherwise choose **Refresh status**, or **Check taskbars again** in that menu |
| The text does not fit | Use a shorter format or a smaller size |
| Your clock is gone after a restart | Turn on [Start with Windows](#start-with-windows), also if the **General** page says that Windows has it turned off. If you moved the portable folder, choose **Repair** there |
| No clock on your second screen | On the **Position** page, set **Displays** to **All displays** |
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

1. On the **General** page, turn off **Start with Windows** and **Open template links**.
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
