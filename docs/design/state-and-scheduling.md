# Clock state and scheduling (pure core)

`reduce(state, event) -> (state, Vec<Effect>)` in `clock-core/src/state.rs` is pure: it
reads no platform time and owns no native resources. The events, effects and their results
are pinned by `clock-core/tests/state.rs`; this page is what a runtime has to honor.

A clock that is *unavailable* (no proven bounds, unknown visibility or no renderable time)
has no window; a *hidden* one keeps the window it has. When several reasons to hide apply,
diagnostics show the first of: session locked, paused by the user, display not selected,
taskbar hidden, full screen.

## What the runtime must do

- **Discovery.** `ShellGeneration` is an Explorer identity, not a request sequence, so two
  responses of one generation cannot be ordered. Keep one request outstanding, ask again
  if the topology changed while it ran, and retry a failed one.
- **CreateOverlay** allocates a hidden window on the UI thread. Never show on creation:
  only **Paint** shows, and showing a hidden window needs a Paint even with unchanged text.
- **Paint has no acknowledgement.** The reducer records the frame as shown, so the runtime
  itself retries render, placement and fit failures, with fresh local time, although the
  text has not changed. A calendar-action fault is not retried: it needs Pause/Resume or
  an Explorer restart.
- **ArmTimer** replaces the one outstanding monotonic wait. Read a fresh local time when
  it fires. Never advance wall time by the wait, assume 24-hour days or infer daylight
  saving rules from a fixed UTC offset.
- **Theme revisions** are equality tokens: every real change of the palette or high
  contrast needs a new one.
- The [calendar pop-up](interaction.md#elevenclock-calendar) is runtime state, not reducer
  state.

Core tests never sleep or read live time.
