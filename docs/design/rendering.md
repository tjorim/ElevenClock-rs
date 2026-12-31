# Clock rendering (DirectWrite)

`clock-windows::render` holds the portable layout, `render/native.rs` the DirectWrite and
Direct2D drawing, `theme.rs` the colors, `matching.rs` the taskbar color and
`runtime/placement.rs` the window rectangles.

## Rules for callers

- The processor draws every window (`D2D1_RENDER_TARGET_TYPE_SOFTWARE`), the calendar and
  Settings too. With the graphics card, its driver is loaded into the app and mostly stays. On
  a laptop with Intel Arc, the clock alone took 21 MB of private working set instead of
  2.4 MB, and the calendar opened in about 200 ms instead of 15 ms.
- `font_size_px`, `scale_dip` and `padding_px` are the only DPI conversions. Direct2D runs
  at 96 DPI over physical pixels, and fonts carry the scale. Screen positions (negative on
  some monitors) never enter layout.
- Text is never wrapped, trimmed or given a wider box. The fit check measures sample dates
  (`WorstCase`), and the exact layout about to be drawn is measured once more. On
  overflow or a draw error the clock is hidden and the reason reported.
- Laying out thousands of sample dates blocks the UI thread, for seconds in a narrow slot.
  So their widths are added up from the characters, and only those that can be the widest
  are laid out. `render/widest.rs` says for which fonts and scripts that is exact; the
  others are laid out in full.
- The render target ignores alpha and is cleared to an opaque background on each paint, so
  the native clock's text cannot show through.
- `WM_PAINT`, `WM_DPICHANGED` and `WM_DISPLAYCHANGE` must `mark_dirty`. The window
  procedure only bumps a counter and validates the rectangle.
- Theme messages go to `AppearanceTracker::observe` and
  `Renderer::refresh_system_font`.
- All rendering objects belong to the UI thread. The caller creates and destroys the
  window, and must drop the surface before destroying it.

## Colors and lines

High contrast wins over every other color, custom ones included. The colors are opaque.
A color read from the taskbar's edge is painted as a 1px line across the top of the clock,
and with the notification area covered a 1px divider marks the boundary between clock and
cover.

The `overlay_evidence` example paints fixed black and white, because its harness checks for
pure-black corners, unless `ELEVENCLOCK_RS_THEME=system` is set. It is a development
switch, not a user setting.

## Matching the taskbar

The only pixels read from the screen are small pieces of the clock's own taskbar, beside
our windows and never under them or under Show Desktop. A hit test makes sure a menu,
tooltip or other window is not read. A read that finds nothing keeps the known color: a
wrong color is worse than an old one.

When no piece is usable, a first read and an announced change (wallpaper, theme, accent,
display, resume, unlock) hide this taskbar's windows for 24 ms and read the place of the
clock itself. The regular check, for slideshows and wallpaper apps that announce nothing,
never hides anything. An announced change is read a little later, after the cross-fade.

Reads ride on wake-ups that exist anyway, the recovery poll and the clock's paints: no
timer is added. The clock has one background color, so over a transparent taskbar on an
uneven picture it can differ slightly from what is beside it.

## Placement

- A taskbar taller than it is wide uses the horizontal rules with x and y swapped, so
  "left" is its top end. No taskbar edge line is painted there and text is never rotated.
- A clock on the taskbar, or moved off it, sits immediately above the taskbar. With the
  desktop pin, a clock that does not overlap the taskbar is not topmost: it is anchored
  directly above the window that draws the desktop icons.
