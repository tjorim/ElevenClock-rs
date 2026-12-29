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
- [x] A word that needs input asks in the bar itself, not in a window
- [x] Help is a page in Settings
- [x] The notes look like Settings, light and dark. Their options are on the Notes page, but they keep a window
      of their own, which opens where it was last.
- [x] They are called Notes everywhere. `jot` is still what you type in the bar.

## 4. Welcome wizard

Modelled on Worktime's. It comes after the settings window, because it shows the same controls one page at a time.

- [x] Five pages: welcome, taskbar clock, command bar, also nice to know, finish
- [x] The clock page builds the format from questions: time, date, day name, week number. The preview follows,
      and nobody has to know codes. "Write it myself" shows them.
- [x] It starts with the week shown: "Time + ISO week date + date". Weeks are what most people want it for.
- [x] After it, only if the clock is on, a page about the calendar. It always shows the calendar as it pops up
      above the clock, also while the switch is off, so that people can judge it, and says that it is a pop-up.
      Off by default: a click on the clock then opens the Windows calendar and notifications. On, notifications
      need Win+N, so say that there. It counts as part of the clock step, so the total stays 5.
- [x] Below that switch a list for the layout: ElevenClock-rs's own **View** choices. The picture follows it, also
      while the switch is off. Spacing, theme and the rest stay in the settings.
- [x] If a click is already set to open a program, the switch says so, and turning it off again restores that.
- [x] The questions belong in ElevenClock-rs, so that its own settings can use them too. Its four presets all
      have an ISO week date and none is a plain time and date.
- [x] Each page says what the part is for, has its switch and one or two choices, and says where to change it later
- [x] The command bar page offers to import words if it finds a SlickRun library
- [x] "Show the time and CPU" starts off when the clock is on, since the clock already shows the time
- [x] "Also nice to know" is an overview of small features, only for the parts that are on: second time zone, full
      date, copying a date from `cal`, calculator, dropping on the bar, countdown, words that do more. Notes is one of them,
      with a switch that is off for new users. Whoever has notes or used Blurt keeps it on.
- [x] The finish page offers to start SlickClock at sign-in, and shows where the tray icon is
- [x] Each page says in one line what else Settings has. The finish page links straight to pages of Settings:
      Clock, Position, Words and Help, for the parts that are on. A link saves the choices and closes the wizard first.
- [x] The welcome page shows pictures of the clock and the bar, and says what each does. Only what can be clicked or
      changed has a border; text to read never looks like a button.
- [x] Back on every page, and a fixed "Step 2 of 5"
- [x] "Maybe later" asks again at the next start. A start at sign-in never opens it.
- [x] It starts from the settings that ElevenClock-rs and older versions already have
- [x] It replaces the clock's own welcome text, and can be opened again from the settings

## 5. A crate for windows

First step before any new feature. The settings window is part of the clock, so whatever SlickClock needs in it
takes a change in ElevenClock-rs first, and Settings runs on the clock's thread even when the clock is off.
Do this after the open pull requests are merged and SlickClock has been tried on real Windows.

- [ ] A crate with the controls, layout, drawing, keyboard, screen reader support and the window itself, and nothing
      about clocks. It starts in the ElevenClock-rs repository, because the clock also has to work on its own.
- [ ] The list of controls and the window code no longer name the clock's own pages
- [ ] The clock's settings, SlickClock's pages and the welcome guide use it, and look and work as before
- [ ] Settings no longer needs the clock's thread
- [ ] Perhaps the notes window too. The command bar keeps its own code: it is one line that has to open at once.

No general plugin system: with two features, it would be a guess at what a third one needs.

## Before sharing it

- [ ] Choose a licence. ElevenClock-rs is Apache-2.0; Blurt has none yet.
- [ ] Check the name for trademarks, given how close it is to SlickRun
