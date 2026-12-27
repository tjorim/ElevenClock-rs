# Calendar themes

A theme sets the colors of the [ElevenClock calendar](design/interaction.md#elevenclock-calendar),
and optionally its font and corners. It does not change the clock on the taskbar or the
Windows calendar.

Choose one in **Settings > Interaction > Calendar theme**, after choosing
*Open the ElevenClock calendar*, and click **Apply**. **Follow the clock**, the default,
gives the light or dark colors that match the clock's text. With a custom clock
background, the background decides: light colors for a light one, dark colors for a dark
one. The built-in themes are
**Harbor**, **Paper**, **Forest** and **Plum**.

Under Windows high contrast the calendar always uses your system colors, whatever theme
is chosen.

## Your own themes

[Design your clock](https://tjorim.github.io/ElevenClock-rs/design/?tab=colors&theme=custom)
on the website previews your colors, warns about hard-to-read ones and downloads a theme
file. It can also open a file you have. Or write the file by hand.

Put theme files in `%LOCALAPPDATA%\ElevenClock-rs\themes`. **Open themes folder** creates
the folder if needed and opens it. One file is one theme:

```json
{
  "version": 1,
  "name": "Ocean",
  "background": "#0B1D2A",
  "text": "#EEF6FB",
  "muted_text": "#9FB6C6",
  "week_numbers": "#6FD6C9",
  "today": "#FFC15E",
  "selected": "#1F4E73",
  "border": "#2C4356",
  "font": "Segoe UI",
  "corner_radius": 8
}
```

| Field | Required | Meaning |
| --- | --- | --- |
| `version` | Yes | The file format. This app reads `1` |
| `name` | Yes | The name in the list: 1 to 48 characters, without spaces at either end |
| `background` | Yes | The calendar's background |
| `text` | Yes | Month, days of the month, buttons, the selected day under **Today** and the frame around it in the grid |
| `muted_text` | Yes | Weekday names, days of other months and the line between months |
| `week_numbers` | Yes | ISO week numbers |
| `today` | Yes | The mark and text of today |
| `selected` | Yes | The fill of the selected day |
| `border` | Yes | Outlines of the calendar, its buttons and the current month's name strip, and the dividing lines |
| `font` | No | The family name of an installed font, 1 to 128 characters |
| `corner_radius` | No | Rounding of highlights and buttons, 0 to 12 pixels at 100% scaling |

Colors are written as `#RRGGBB`. All seven are required, so a theme never mixes its own
colors with the clock's. There are no separate light and dark colors in one file.

Two colors are derived, not written in the file:

- Text on the selected day is `text` or `background`, whichever reads better on
  `selected`. If neither is readable there, it is black or white.
- The fill under the pointer is `background` moved slightly towards `text`. If that would
  make readable text hard to read, the pointer gets an outline instead.

Without `font` or `corner_radius` the calendar uses its usual font and corners. A font
that is not installed is replaced by the system font. The calendar does not change size
for a font, so a wide one can be cut off. Windows draws the corners of the window itself.

## Rules for files

- The file name ends in `.json`, is at most 64 characters, does not start with a dot and
  is not a name Windows reserves, such as `con.json`.
- The file is UTF-8 and at most 8 KB.
- Unknown or repeated fields, other versions, values outside the ranges and `null` make
  the file unusable.
- Only files directly in the folder are read. Links, and a themes folder that is itself a
  link, are not followed.
- The list shows the first 50 `.json` files by file name. Two themes with the same name
  are shown with their file names.

The choice is saved as the file name, so a renamed file has to be chosen again.

## Changes and problems

The calendar reads the chosen file each time it opens: save the file, then open the
calendar again. Nothing watches the folder, and with *Follow the clock* or a built-in
theme no file is read. Settings reads the folder again when you go to the theme list.

If the chosen file is missing or unusable, the calendar opens with *Follow the clock* and
the app log says why, without the file's name or location. Settings shows the reason
below the list. It also warns when a color is hard to read on the background (a contrast
below 4.5 to 1); you can still apply the theme.

Updating and uninstalling ElevenClock-rs keep the themes folder.
