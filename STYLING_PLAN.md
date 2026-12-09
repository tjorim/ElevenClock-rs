# Font styling & click action — draft plan

Status: DRAFT, pre-implementation. This file is a working document; it gets
absorbed into `docs/` (design notes) and deleted when the work lands.

Feature request: font color, bold/italic (minimum); font family, font size,
overlay growth, configurable left-click action (stretch).

## What already exists (so we build on it, not around it)

- **Font size is already a preference**: `Preferences::font_size_pt` (validated
  6–24 pt, spin control in Settings). Nothing new needed for "set font size".
- **Font family is pinned to the system message font** (`lfMessageFont`, Segoe UI
  fallback) in `render/native.rs`, with `refresh_system_font()` already wired.
- **Color is theme-resolved and opaque** (`theme.rs` → `Palette`); the brush cache
  is keyed on `Palette`. High contrast (`COLOR_WINDOW`/`COLOR_WINDOWTEXT`) always
  wins today.
- **Bold/italic**: `DWRITE_FONT_WEIGHT_NORMAL` / `DWRITE_FONT_STYLE_NORMAL` are
  hardcoded imports; DWrite supports weight/oblique natively — this is small.
- **The overlay never grows.** Overflow is measured by pure, unit-tested layout
  code (`render.rs`: `WorstCase`, `plan_fit`) and the overlay is *hidden* on
  overflow. An `auto_fit` helper already exists.
- **Left click currently means exactly one thing**: send Win+N (native calendar),
  decided in `runtime.rs` ("A left click, or a screen-reader Invoke"). Settings
  are JSON with a version gate (`preferences_store.rs`, `VERSION = 2`,
  `deny_unknown_fields`).
- Settings dialog is a hand-rolled Win32 DIALOGEX in `clock-app/resources/settings.rc`
  wired by `clock-windows/src/settings.rs` + `settings_model.rs` (portable draft/
  validation logic, tested on any host).

## Phase 1 — minimum: font color, bold, italic

Data path, following the existing layering (core validates, windows renders):

1. **`clock-core` preferences**: add
   - `font_color: Option<Color>` where a small validated `Color { r, g, b }` lives
     in core (no Windows types). Draft/editable string form is `#RRGGBB`
     (`None` = theme default). Validate in `Preferences::validate`; new
     `PreferencesError` variant + Display message; `TryFrom<&str>`.
   - `bold: bool`, `italic: bool` on `Preferences`, accessors on
     `ValidatedPreferences`.
2. **`clock-windows` persistence**: extend the serde `Document` shape in
   `preferences_store.rs`. New fields are `Option`/defaulted so **old files
   keep loading** (missing field → default). Decide: bump `VERSION` to 3
   (older app then shows the honest "unsupported version, saving disabled")
   vs. stay at 2 and rely on `deny_unknown_fields` producing `DamagedData` on
   downgrade. **Recommend bump to 3** — it's the designed failure mode.
3. **Render** (`render/native.rs`):
   - Bold/italic → `DWRITE_FONT_WEIGHT_BOLD (700)` / `DWRITE_FONT_STYLE_OBLIQUE`,
     fed into `text_format()`; cache key gains the style bits (it already keys on
     font px + generation).
   - Font color → second solid brush for text (current brush is the background),
     cache key gains the color. High contrast must still win (existing rule).
   - `WorstCase`/overflow: measurement flows through the same `text_format`, so
     bold's wider glyphs are measured correctly for free *if* the style is part
     of the fingerprint — verify and extend the fingerprint if needed.
4. **Settings UI**: Appearance tab gets a color row. **Open question A**: plain
   `#RRGGBB` edit field (+ live preview in the format preview), or a standard
   `ChooseColorW` picker? Recommend: hex field — simpler, testable, typeable;
   picker can follow.
5. **Docs/tests**: `docs/design/{preferences,rendering,settings}.md`,
   `settings_model` + core tests for validation, Windows CI render test for
   bold/italic pixels. Cross-target clippy per AGENTS.md.

## Phase 2 — stretch: font family

- `Preferences::font_family: Option<String>` (None = system font). Validate that
  the family exists on the machine — otherwise a typo silently falls back and the
  user thinks it's broken. Validation needs a "is this font installed?" check:
  GDI `EnumFontFamiliesEx` is the cheapest addition to `bindings.txt`.
- `Renderer` already supports re-reading the family (`refresh_system_font`);
  extend it to accept an override.
- Settings UI: editable text field (not a combo — installed-font lists are long
  and locale-dependent; a field with a "system default" placeholder is enough).

## Phase 3 — stretch: grow the overlay — RESOLVED: auto-shrink, already shipped

Decision (confirmed by the user after field testing): **auto-shrink-to-fit**.
And it is *already the behaviour*: `render.rs::auto_fit` tries the configured pt,
then steps down whole points to a 6 pt floor, and `Renderer::plan_fit` already
routes every fit decision through it — the Settings help text ("Text automatically
shrinks to fit, down to 6 pt") and the runtime tests (a 24 pt multi-line format
paints at a smaller size) prove it. **No new code.** The only remaining work is
the docs line in `STYLING_PLAN.md` status absorbing into `docs/design/rendering.md`
if it isn't stated there already.

The honest limits of what auto-shrink cannot do, kept for the record: **the overlay cannot meaningfully grow past the stock
clock.** It is sized to the verified native-clock rectangle precisely so it covers
only that. Growing it covers neighboring tray content or gets clipped by the
taskbar; and "grow the Windows 11 taskbar" is not supported by any official API
(the taskbar is a shell window; the only lever is the unsupported
`TaskbarSi`-style registry territory the original ElevenClock avoids).

(The options considered earlier — A: auto-shrink ✅ chosen and shipped, B: grow
within the monitor, C: grow the taskbar — are moot; the Phase 5b notification
cover is the one deliberate, opt-in exception to "covers only the stock clock".)

## Phase 4 — stretch: configurable left-click action

- **`clock-core`**: `Preferences::on_left_click: ClickAction`
  (`Calendar` | `Launch(String)`), length-capped, control characters rejected in
  `validate()`. Default `Calendar` = current behavior.
- **Runtime**: the single decision point (`runtime.rs`, the "left click /
  UIA Invoke" event) branches: `Calendar` → today's Win+N; `Launch` → new native
  launcher. **Open question C**: launch a single program/document by path via
  `ShellExecuteW` (handles .exe, documents, URLs; no arguments), or parse a full
  command line with arguments (`CommandLineToArgvW` + `CreateProcess`)? Recommend
  path-only via `ShellExecuteW` for safety (no shell, no argument-injection
  surface); command lines with arguments are a power-user footgun.
- Launch failures: user-visible notice + generic log line (no path in diagnostics,
  per the redaction rules); never crash, never block the UI thread longer than the
  spawn itself.
- **Settings UI**: new control on the Interaction/General tab: "Open Windows
  calendar (default)" vs "Open a program/document" + edit field + optional Browse
  (`GetOpenFileNameW`). Portable rules in `settings_model`, tested anywhere.
- UIA accessibility: Invoke keeps doing "the same as a left click" — whatever
  that is now. Docs table in `interaction.rs` and `docs/design/interaction.md`
  updated.

## Phase 5 — stretch: taskbar-matched background + notification-area cover

New stretch goals from the Phase 1 field test (screenshot: overlay bg is the
hard-coded `(32,32,32)` while the semi-transparent taskbar behind it is a
different color, e.g. `(22,45,45)` on a teal wallpaper; the taskbar's own
bright 1px top edge is also missing where the overlay sits). Keep everything
opaque and low-footprint — no layered windows, no per-frame work.

### 5a. Auto-matched background ("measure the user's taskbar") — DONE, FIELD-VERIFIED 2026-12-09

User VM check: "color match is extremely close, and the edge on top lines up
perfectly." No degenerate-sample fallback needed yet; keep it in reserve.

Shipped as a fourth theme entry, "Match taskbar" (`Theme::TaskbarMatch`), in the
existing theme pulldown: no new store field, no version bump. The native layer
hides the overlays, sleeps one frame (24 ms) so DWM recomposes without us, screen-
captures the clock region via a 32bpp DIB BitBlt, reduces it by *mode* (most
frequent exact RGB — the background is the majority, glyph strokes the minority),
and takes the top row's mode as the 1px edge line. The sample is cached per
resolved appearance and only re-taken on appearance changes — never per frame,
never on a timer. A failed or degenerate sample falls back to the System palette
path. High contrast still always wins.

Today `theme.rs` resolves palettes from registry/system settings only — its module
doc explicitly promises "no screen pixels are ever sampled". The user wants the
overlay to *blend* with the wallpaper-tinted, semi-transparent taskbar, which no
registry read can give (the composite depends on wallpaper + acrylic). Options,
cheapest first:

- **A. One-shot pixel sample (recommended).** When the overlay is created or the
  appearance changes (`WM_THEMECHANGED` / `WM_DWMCOLORIZATIONCOLORCHANGED` /
  `ImmersiveColorSet` — the tracker already observes these), sample the actual
  composited taskbar strip once per event: `GetDC(taskbar)` + `BitBlt` into a
  1×N DIB, take the median/average RGB of the clock area's rows, use it as the
  overlay background. Cost: one GDI blit of ~200×48 px per theme change — nothing.
  Caveats to decide: `GetDC` on Explorer's window usually *does* return the DWM
  composited surface for the taskbar (unlike most modern windows), but this must
  be verified on the real target builds; fallback to the registry accent read
  (`AccentColorMenu`, already implemented) when the sample fails or is suspicious
  (all-black/all-white). High contrast still wins, always.
  - **Decided (2026-12-09, user question answered): several pixels, mode-reduced;
    one-shot per event; no periodic poll.** Capture the screen strip over the clock
    rect (screen DC, so acrylic blending is included — a `GetDC(taskbar)` capture
    may miss it), reduce by *mode* of exact RGB (background is the majority; glyph
    strokes are the minority), never a single pixel (dither noise). Sample while our
    own overlay is hidden (hide → BitBlt → show), else we record ourselves. Triggers:
    startup, discovery (rect becomes known), appearance-change events only — a
    minute-scale timer adds wakeups for a value events cover and can catch transient
    states (mid-Explorer-restart) as real.
- **B. Registry accent only.** Already exists for the accent-enabled dark case;
  misses transparency/wallpaper blending entirely. Not enough for the goal.

Design points either way:

- New preference, e.g. `Theme::TaskbarMatch` (a fourth theme choice) or a boolean
  "match taskbar color" — store shape change → `VERSION` 5 → 6 (the designed
  failure mode: older apps refuse to save).
- The sampled color also drives the **1px top edge**: sample the taskbar's top
  row(s) at the overlay's x-range and paint that line at the overlay's top edge
  (draw it in `paint` before/after `Clear`; it's a 1px fill rect, free).
- Portable core: the *decision* (sampled color → palette kind, edge-line color)
  lives in `theme.rs`/`settings_model` as pure functions with unit tests; only the
  BitBlt itself is `native.rs`. Update the `theme.rs` module doc when the
  "no pixel sampling" promise changes.

### 5b. Cover the notification area (optional, off by default) — DONE, awaiting field check

Shipped: Interaction-tab checkbox (store v6). The overlay's placement grows
right across the tray buttons up to Show Desktop's left edge (never covering it).
Field check (2026-12-09): `HTTRANSPARENT` fallthrough passed hover but ate
clicks on the user's shell build, so the strip answers `HTCLIENT` and the app
synthesizes the notification center (Win+N) from strip clicks; the tray buttons
under the strip are therefore not clickable by design. FIELD-VERIFIED 2026-12-09
(bc9): strip click logs `cover strip` and opens the notification center. Click
classification uses GetCursorPos, not the message's packed words, which proved
untrustworthy in the field. Discovery re-probes
when the tray changes (toast bell appearing), so the strip adapts on its own.
The clock/strip divider is a subtle +-16 luminance step off the background.

The user wants an opt-in setting to let the overlay grow rightward over the Win11
notification/bell area to reclaim the empty strip. The discovery layer already
knows this geometry: `taskbar/candidate.rs` classifies `SystemTray.OmniButtonLeft`
vs `OmniButton` (merged), sees `OmniButtonRight` (bell) and
`SystemTray.ShowDesktopButton` as neighbours, and `geometry::validate_candidate`
rejects any overlap with neighbours.

- New preference `cover_notifications: bool` (store v6). Default off.
- Helper/protocol: when enabled, report the bell/notification rect as an
  *overridable* neighbour instead of a rejecting one. Keep Show Desktop always a
  hard exclusion (covering it would trap clicks). Bound the grown rect to the
  taskbar rect (existing check).
- Overlay bounds = clock rect grown right across the notification region only.
- **Hit-testing for the grown strip — DECIDED (user confirmed variant B):**
  - **(b) Click-through (CHOSEN — user confirmed 2026-12-09):** the overlay stays
    ONE window;
    its `WM_NCHITTEST` returns `HTTRANSPARENT` for points inside the grown strip
    and `HTCLIENT` for the clock rect. Clicks on the strip land on the real tray
    buttons underneath, so the bell/notification centre keep working natively —
    no extra window, no layered window, no per-frame work, zero flicker. The tray
    icons under the strip stay functional but invisible; that is the point of the
    cover (a clean strip), and functionality is preserved.
  - **(a) Hover-reveal (deferred refinement):** temporarily reveal the hidden
    buttons while the pointer is over the strip. Costs: the strip must then be
    `HTCLIENT` (so we receive the mouse moves), which conflicts with click-through
    — our window would swallow the tray icons' own hover/click states and we would
    have to re-route them; plus enter/leave tracking and a re-cover timer (flicker).
    It is polish, not correctness; revisit only if the invisible-but-clickable
    strip proves confusing in the field.
  - Show Desktop stays a hard exclusion either way (covering it traps clicks;
    click-through would also fix that, but the button is tiny and load-bearing —
    leave it visible).
- Settings UI: one checkbox on the Appearance page + a docs note; `settings_model`
  rules (e.g. force-off on secondary taskbars?) tested on any host.

### 5c. Edge slivers (field note, 2026-12-09) — DONE, awaiting field check

`EDGE_SLIVER = 3` physical px per side (measured 3 px on the VM crop, not the
guessed 5); the placement rect grows both sides, clamped to the taskbar rect.
Tune against the VM before freezing.

The user's VM shows ~5px of the *native* clock's drawn edges poking through on
both sides of the overlay: the shell's UIA clock rectangle is a hair tighter than
what the native clock actually paints, so our opaque window is a few px narrow.
(Their screenshot: slivers left and right; the ~1-2px black bottom edge sat
outside the VM screen — not a defect.)

- Fix shape: grow the overlay's *placement* bounds by a small constant (≈5
  physical px, maybe DPI-scaled) on each side, after discovery validation — same
  bounds-grow helper 5b needs for the right side, so one mechanism covers 5b +
  5c.
- Cost, stated plainly: the grow covers ~5px of the neighbouring tray icons'
  inner edges (visual) and clicks there hit the overlay (left click = the click
  action) instead of the icon. Acceptable for a sliver fix; field-verify the
  constant on the VM before freezing it.

**Suggested order:** 5a first (it also fixes the top edge, low risk, big visual
win), 5b after (touches discovery validation + hit-testing).

## Cross-cutting work (each phase)

- `bindings.txt` + `cargo run -p clock-bindgen` for any new Win32 names
  (`ChooseColorW`?, `ShellExecuteW`?, `EnumFontFamiliesEx`?).
- Store shape changes → `VERSION` policy (Phase 1 decision).
- Docs: `docs/design/preferences.md`, `settings.md`, `rendering.md`,
  `interaction.md`; FORMAT.md untouched (format language is unaffected).
- Checks per AGENTS.md: `cargo fmt`, clippy workspace (host +
  `x86_64-pc-windows-msvc` target), portable tests on Linux; real Win32 behavior
  verified by the Windows CI jobs.

## Open questions — all answered

- **A.** Color input: `ChooseColorW` basic picker (chosen — no new deps). ✅ done in Phase 1
- **B.** Overlay growth: **auto-shrink-to-fit** — and verified it already ships
  (`auto_fit` in `render.rs`, wired in `render/native.rs::plan_fit`). No work.
- **C.** Click action: path-only via `ShellExecuteW` accepted.
- **D.** Preferences `VERSION` 2 → 3 accepted; older installed apps will refuse
  to edit saved settings until updated.
- **E.** Phase 5 background match: user wants *measured* blending (sample the
  real composited taskbar, not just registry accent) — decided to include; auto
  by default when the theme is "match", per-wallpaper.
- **F.** Notification-area cover: agreed as opt-in setting (off by default).

## Status

- **Phase 1 (color, bold, italic): COMPLETE** — verified on Windows 11 25H2 by the
  user (Apply repaints immediately; ChooseColorW picker works; picker opens with a
  short delay, cosmetic). Core `FontColor`/`TextStyle`, store v3 (fixtures + tests),
  DirectWrite weight/style + custom brush (high-contrast palette still wins), settings
  Appearance page (Bold/Italic checks, Custom color checkbox + `ChooseColorW` picker).
- **Phase 2 (font family): IMPLEMENTED** — `Preferences::font_family`
  (None = system font), store v4 (v1–v3 readable), `Renderer::set_font_family`
  override, existence check via the DWrite system font collection (a family that
  is not installed is reported and blocks Apply), family-only changes repaint the
  overlays. The Appearance control is an editable pulldown listing the installed
  families. Host checks green; Windows CI green; field-verified by the user.
- **Phase 4 (left-click action): IMPLEMENTED** — `Preferences::click_action`
  (`Calendar` default, or `Launch(path)`), store v5 (v1–v4 readable), structural
  validation in core and in the settings model (empty/control/over-length blocks
  Apply), the runtime click seam branches to `ShellExecuteW "open"`; a failed
  launch keeps the overlays, logs one generic line (no path) and shows a tray
  balloon. Settings: radio pair + path field + Browse (`GetOpenFileNameW`).
  UIA Invoke rides the same seam. Portable tests cover the dirty gate, validation
  and the store round-trip; Windows CI + field test pending.
- **Remaining:** Phase 3 — resolved, no code needed (auto-shrink already ships).
  Phase 5 (taskbar-matched background + 1px top edge; opt-in notification cover,
  store v6). Absorb this file into `docs/design/` and delete when work lands.