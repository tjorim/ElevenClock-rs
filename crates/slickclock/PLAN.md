# Plan

## Rules

- Fix and improve the clock in ElevenClock-rs and the bar in `crates/blurt`. SlickClock only joins them.
- ElevenClock-rs keeps working on its own. The command bar is only part of SlickClock.

## 1. Safe to use every day

- [ ] Try it on real Windows 11, with one and several screens
- [x] Start at sign-in once, from the settings window
- [x] Turn off the clock's update check, which looks for ElevenClock-rs releases
- [x] Settings, words and notes in SlickClock's own folder, as JSON and plain text. The clock's settings stay shared
      with ElevenClock-rs.
- [ ] Build on GitHub. The workflow is there; GitHub refuses to start it until the account's billing is fixed.

## 2. One program

- [x] One tray icon and menu instead of two
- [x] Switches for the clock and the command bar
- [ ] Tell people about the clock's problems and updates, which its own tray icon used to do
- [x] SlickClock's own name in the settings window
- [x] Its own icon there and on `slickclock.exe`
- [x] Its own name and version on the Support page
- [ ] Clicking the clock can open the command bar
- [ ] Words for the clock, such as opening its calendar and settings
- [ ] Hide the bar's own clock when the taskbar clock is showing

## 3. Shared parts

- [ ] Blurt uses `clock-core` for dates, week numbers and time zones
- [x] One settings window, with all the switches: clock, bar, notes, and the bar's own clock
- [x] Words, notes and bar options as pages in it
- [x] "When you click the clock" keeps ElevenClock-rs's full list: Windows calendar (the default), the clock's own
      calendar with its layout, or a program or document. The wizard only has a switch for the calendar.

### One look

Blurt's own windows go, one round at a time.

- [x] Setup, new words and the word list are the Words page. `cal` opens the clock's calendar.
- [x] The Words page has the list beside the selected word, as Blurt's own window does
- [ ] A word that needs input asks in the bar itself, not in a window
- [ ] Help is a page in Settings
- [ ] Jot looks like Settings, light and dark. Its options are on the Notes page; the notes keep their own window.

## 4. Welcome wizard

Modelled on Worktime's. It comes after the settings window, because it shows the same controls one page at a time.

- [ ] Five pages: welcome, taskbar clock, command bar, notes, finish
- [ ] The clock page builds the format from questions: time, date, day name, week number. The preview follows,
      and nobody has to know codes. "Write it myself" shows them.
- [ ] After it, only if the clock is on, a switch for the calendar pop-up, with a picture. Off by default: a click
      on the clock then opens the Windows calendar and notifications. On, it opens the clock's own calendar with
      week numbers, and notifications need Win+N, so say that there. It counts as part of the clock step, so the
      total stays 5.
- [ ] Below that switch, while it is on, a list for the layout: ElevenClock-rs's own **View** choices. The picture
      follows it. Spacing, theme and the rest stay in the settings.
- [ ] If a click is already set to open a program, the switch says so, and asks before replacing that.
- [ ] The questions belong in ElevenClock-rs, so that its own settings can use them too. Its four presets all
      have an ISO week date and none is a plain time and date.
- [ ] Each page says what the part is for, has its switch and one or two choices, and says where to change it later
- [ ] The command bar page offers to import words if it finds a SlickRun library
- [ ] The finish page offers to start SlickClock at sign-in, and shows where the tray icon is
- [ ] Back on every page, and a fixed "Step 2 of 5"
- [ ] "Maybe later" asks again at the next start. A start at sign-in never opens it.
- [ ] It starts from the settings that ElevenClock-rs and older versions already have
- [ ] It replaces the clock's own welcome text, and can be opened again from the settings

## Before sharing it

- [ ] Choose a licence. ElevenClock-rs is Apache-2.0; Blurt has none yet.
- [ ] Check the name for trademarks, given how close it is to SlickRun
