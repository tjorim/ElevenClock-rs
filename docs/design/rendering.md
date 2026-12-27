# Clock rendering (DirectWrite)

## Renderer API (`clock-windows`)

| Item | Where | Contract |
| --- | --- | --- |
| `font_size_px(pt, dpi)`, `scale_dip`, `padding_px` | `render.rs` | The only DPI conversions. Direct2D runs at 96 DPI over physical pixels; fonts carry the scale (`pt × dpi / 72`). `None` for zero inputs. |
| `PixelSize::of(PhysicalRect)` | `render.rs` | Signed physical rectangles are reduced to a size only at the render boundary. Positions (including negative monitor coordinates) never enter layout. |
| `WorstCase::for_format(&CompiledFormat)` | `render.rs` | Every distinct line the format yields over 2026‑01‑01..2028‑12‑31 × five wall times: all month/day names, year boundaries, ISO week 53 (2026), leap day (2028), AM/PM. Content-addressed `fingerprint()`. Compute once per committed preferences. |
| `TextMeasurer`, `required_size`, `plan_fit` → `Fit::{Fits(Layout), Overflow(Overflow)}` | `render.rs` | Pure and fully unit tested. Width = widest candidate + both paddings; height = per-line tallest candidate, summed. `Overflow` carries `required`/`available` and `width_exceeded()`/`height_exceeded()`. |
| `Renderer` | `render/native.rs` | UI-thread factories (single-threaded D2D, shared DirectWrite), the system UI font (`lfMessageFont`, Segoe UI fallback) and an optional user family override (`set_font_family`; existence checked via the DWrite system font collection). `refresh_system_font()` after settings changes. `!Send`. |
| `ClockSurface::paint(&Renderer, &PaintRequest) -> Result<PaintOutcome, RenderError>` | `render/native.rs` | `Painted`, `Unchanged` (identical text/palette/font/style/alignment/colour/region on a live device) or `Overflow`. Overflow draws nothing: the runtime must hide that monitor's overlay. A custom text colour applies unless the resolved palette is high contrast. When a sampled taskbar edge colour is present, a 1px line of it is painted across the top edge. Text is fitted in `text_area`. By default that is the native clock's rectangle inside the window, so the text stays put when slivers or the notification cover grow the overlay. Extra width and a horizontal offset let the text use the added space. When the clock is on the left of the taskbar, the text fills that left window. A second overlay paints only the background over the Windows clock unless covering is turned off. If the left interval cannot hold the overlay and covering is off, the custom clock sits off the Windows slot instead of replacing it. The cover fill recreates the render target once after `D2DERR_RECREATE_TARGET`. Alignment is left, centre (default) or right within that area. The background fills the whole window. With the notification-area cover on, a 1px vertical divider marks the clock/cover boundary (a +-64/255 luminance step off the background). |
| `ClockSurface::{mark_dirty, invalidate_device}` | `render/native.rs` | Force a repaint; discard device-dependent objects (what `D2DERR_RECREATE_TARGET` does internally, with one automatic retry). |
| `theme::{fallback, text_color, taskbar_palette, clock_palette, needs_sample, TaskbarColors, Palette, SystemAppearance, AppearanceTracker}` | `theme.rs` | High contrast (system `COLOR_WINDOW`/`COLOR_WINDOWTEXT`) always wins. Otherwise the clock has the colors read from its taskbar, and until there are any, those of the Windows mode (`fallback`). Opaque colors only. The text is that of the Windows mode (black in light, white in dark), and the other one only when its contrast is under 4.5 to 1; the mode's own returns at 5 to 1, so the text does not flip at the limit. A custom background takes the taskbar's place for the clock windows (`clock_palette`, without the edge line); the taskbar is then read only when it has a cover (`needs_sample`). |
| `matching::{free_regions, read, Matching}` | `matching.rs` | Where to read the taskbar's color, what counts as a usable read, what is remembered per taskbar and when to look again. Portable; see [Matching the taskbar](#matching-the-taskbar). |
| `theme::{system_appearance, is_appearance_message}` | `theme.rs` | Windows-only queries. The tracker yields the reducer's `ThemeChanged { revision }` only when the resolved appearance really changed. |

### How the runtime drives it

On `CreateOverlay`/`SetBounds` size the HWND to the placed overlay rectangle
(the verified clock, plus slivers, optional notification cover, extra width and
horizontal offset, or the left of the taskbar with an optional cover over the
Windows clock) and call `paint` on `Effect::Paint`. Build `PaintRequest` from the reducer's committed
preferences (`font_size_pt`), the taskbar's colors from `Matching`, the
overlay's discovered `dpi`, the effect's `ClockText` and a `WorstCase` computed from
`preferences.format()`. Hide the overlay on `PaintOutcome::Overflow` (and on `Err`)
and surface the `Overflow` values in Settings/diagnostics. Route
`WM_SETTINGCHANGE`/`WM_THEMECHANGED`/`WM_SYSCOLORCHANGE`
(`is_appearance_message`) to `AppearanceTracker::observe`, and call
`Renderer::refresh_system_font`. A `WM_PAINT`, `WM_DPICHANGED` or
`WM_DISPLAYCHANGE` must call `mark_dirty` (the overlay prototype shows the pattern:
the window procedure only bumps an epoch counter and validates the rectangle).

## Matching the taskbar

The only pixels read from the screen are small pieces of the clock's own taskbar.
`runtime::Runtime` keeps the result per taskbar and drops it with the taskbar, so an
Explorer restart or a removed display starts afresh. A read that finds nothing keeps the
color that was known: a wrong color is worse than an old one.

**Where.** A piece of empty taskbar beside our own windows: 48 by 5 pixels at 100%
scaling, along the edge that faces the screen, of which the outer 2 rows are not counted
(on a side taskbar, a strip 3 wide and 48 long). Up to four pieces are tried, before and
after our windows, never under them or under Show Desktop. A piece is used only when a
hit test at both ends finds the taskbar, so a menu, a tooltip or another window over it
is not read, and when 90% of it is one color (within 8 per channel).

When no piece is usable, a first read and an announced change hide this taskbar's
windows for 24 ms and read the place of the clock itself, where half of the pixels must
be one color. The regular check never hides anything.

**When.**

| Read | When |
| --- | --- |
| First | With the taskbar's first paint |
| Announced | 2 s after a wallpaper, theme, accent or display change, a resume or an unlock, so that the cross-fade is over. More announcements put it off, at most 6 s after the first |
| Regular | 10 s after the last one, for slideshows and wallpaper apps that announce nothing |

Both later reads ride on wake-ups that exist anyway, the 2-second recovery poll and the
clock's paints: no timer is added. Nothing is read while the clock is hidden, the session
is locked, under high contrast, or when nothing drawn uses the color. The clock is
repainted only when a channel differs by more than 3 or the text color changes.

The clock has one background color. Over a transparent taskbar on an uneven picture, it
can differ slightly from what is right beside it.

## Placement

`runtime/placement.rs` is the portable rule set from the verified Windows clock, Show
Desktop, taskbar and monitor rectangles to the windows of one taskbar: the clock, an
optional second clock and an optional cover over the Windows clock or the notification
area.

- **Side taskbars.** A taskbar taller than it is wide uses the horizontal rules with x
  and y swapped, so "left" is its top end. Cover strips, the text area and the divider
  run from top to bottom (`PaintRequest::vertical`), both offsets move the clock along
  the bar, and no taskbar edge line is painted. Text is never rotated.
- **Second clock.** One clock takes the Windows clock's place and one the far end of
  the taskbar. The far one is left out when it has no room.
- **Off the taskbar.** A top or bottom screen location, or a vertical offset on a
  horizontal taskbar, moves the clock in screen coordinates. It stays on its monitor,
  never covers Show Desktop, and leaves the Windows clock visible unless covering is on.
- **Layers.** A clock on the taskbar, and one moved off it, sits immediately above the
  taskbar. With the desktop pin, a clock that does not overlap the taskbar is not
  topmost and is anchored directly above the window that draws the desktop icons.

## Behavior notes

- Text is single-line-per-format-line, `NO_WRAP`, centered, no trimming; the exact
  layout that will be drawn is measured once more and reported as overflow if it
  exceeds the box. The region is never widened.
- The render target has `D2D1_ALPHA_MODE_IGNORE` and is cleared to the opaque
  palette background each paint, so no native text can show through.
- Cached per surface: text format (by pixel size/font generation), solid brush (by
  palette), worst-case verdict (by font, region, padding, format fingerprint) and
  the last painted state. Resize reuses the target; failures drop it.
- The `overlay_evidence` development example paints fixed black/white (its
  harness checks pure-black corners) unless `ELEVENCLOCK_RS_THEME=system` is set,
  which uses the live Windows colors, high contrast included.

## Resource ownership

Everything is owned by the UI thread that created it and is `!Send`: `Renderer`
(D2D/DWrite factories), each `ClockSurface` (`ID2D1HwndRenderTarget`, brush, text
format) and the HWND passed in, which the caller creates and destroys. All objects
are COM references released by `Drop`; there are no raw handles. The
[calendar pop-up](interaction.md#elevenclock-calendar) takes its
target and text layouts from the same `Renderer` and releases them when it closes. Drop a surface
before destroying its window (the overlay prototype declares the surface field
first). Nothing native crosses a worker channel.

## Tests

Portable tests cover DPI conversion at 100/125/150/200%, DIP rounding/saturation,
negative-coordinate regions, worst-case coverage (months, ISO week 53, year
boundary, leap day), width/height overflow, exact-fit boundaries, "future text
overflows though today fits", invalid measurements and palette/high-contrast
resolution. `tests/render_native.rs` adds real DirectWrite/Direct2D checks (all
four scales, no-repaint/theme repaint, long-format overflow, future month overflow,
height overflow, resize, and a device-loss + surface-churn handle/GDI/USER count
check), run by the Windows CI job.
