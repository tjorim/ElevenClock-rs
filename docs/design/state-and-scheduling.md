# Clock state and scheduling (pure core)

`reduce(state, event) -> (state, Vec<Effect>)` in `clock-core/src/state.rs` is pure: it
reads no platform time and owns no native resources. The events, effects and their results
are pinned by `clock-core/tests/state.rs`; this page is what a runtime has to honor.

A clock that is *unavailable* (no proven bounds, unknown visibility or no renderable time)
has no window; a *hidden* one keeps the window it has. When several reasons to hide apply,
diagnostics show the first of: session locked, paused by the user, display not selected,
taskbar hidden, full screen.

## A second time zone

The reducer holds no zone rules ([why](../decisions.md#time-zone-rules-stay-with-windows)).
Each time event carries `Times`: local time and, while the
clock or its tooltip shows a part of the second zone, that zone's time at the same instant.
`ArmTimer` waits for the first second or minute boundary of either. Windows zones are whole
minutes apart, so those coincide, and a daylight-saving change in only one zone is picked
up by the next wake, which even a format with only a date has each minute.

`PreferencesApplied` carries a new reading when another zone comes into use, so that the
first paint has the right time. Without one, the old zone's time is dropped.

## What the runtime must do

- **Second zone.** The runtime has Windows' rules for the zone read only while something
  shows it: at start, when the choice comes into use and when Windows reports a time or
  zone change (`WM_TIMECHANGE`, also after sleep and unlock), never on a tick. A tick only
  converts the instant (`SystemTimeToTzSpecificLocalTimeEx`, which applies the rules of
  that year). The zone is saved by its registry key name, which is the same in every
  display language. A zone this PC does not have gives no second time.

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
