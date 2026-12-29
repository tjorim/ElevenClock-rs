# Plan

## Rules

- Fix and improve the clock in ElevenClock-rs and the bar in Blurt. SlickClock only joins them.
- Both programs keep working on their own.

## 1. Safe to use every day

- [ ] Try it on real Windows 11, with one and several screens
- [ ] Start at sign-in once. Both parts have their own setting, and each would register SlickClock.
- [ ] Turn off the clock's update check, which looks for ElevenClock-rs releases
- [ ] Decide whether settings, words and notes stay shared or move to SlickClock's own folder
- [ ] Build on GitHub, which needs access to the private Blurt repository

## 2. One program

- [x] One tray icon and menu instead of two
- [x] Switches for the clock and the command bar
- [ ] Tell people about the clock's problems and updates, which its own tray icon used to do
- [ ] SlickClock's own name and icon in the settings windows and on `slickclock.exe`
- [ ] Clicking the clock can open the command bar
- [ ] Words for the clock, such as opening its calendar and settings
- [ ] Hide the bar's own clock when the taskbar clock is showing

## 3. Shared parts

- [ ] Blurt uses `clock-core` for dates, week numbers and time zones
- [ ] One settings window, with all the switches: clock, bar, notes, calendar, and the bar's own clock
- [ ] Words, notes and bar options as pages in it

## Before sharing it

- [ ] Choose a licence. ElevenClock-rs is Apache-2.0; Blurt has none yet.
- [ ] Check the name for trademarks, given how close it is to SlickRun
