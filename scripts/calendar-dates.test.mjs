import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import {
  CalendarState, MIN_DAY, MAX_DAY, dayNumber, dayParts, monthOf, inRange, isoWeek,
} from '../site/src/scripts/calendar-dates.js';
import { calendarLayout, SPACINGS } from '../site/src/scripts/calendar-layout.js';
import { renderDay } from '../site/src/scripts/format.js';

// crates/clock-core/tests/calendar_vectors.rs makes this file from the app's state.
const vectors = JSON.parse(await readFile(new URL('../crates/clock-core/tests/fixtures/calendar-vectors.json', import.meta.url), 'utf8'));

const day = text => {
  const [year, month, date] = text.split('-').map(Number);
  return dayNumber(year, month - 1, date);
};
const dayText = number => {
  const { year, month, day: date } = dayParts(number);
  return `${year}-${String(month + 1).padStart(2, '0')}-${String(date).padStart(2, '0')}`;
};
const monthText = month => `${Math.floor(month / 12)}-${String(month % 12 + 1).padStart(2, '0')}`;

function screen(state) {
  const grids = Array.from({ length: state.grids }, (_, slot) => {
    const { month, weeks } = state.gridAt(slot);
    return {
      month: monthText(month),
      start: dayText(weeks[0].days[0].date),
      weeks: weeks.map(week => week.week),
      days: weeks.map(week => week.days.map(cell => !state.shows(cell) ? ' '
        : !cell.inRange ? 'x' : state.isDimmed(cell) ? 'd' : '.').join('')),
    };
  });
  const result = { selected: dayText(state.selected), grids };
  if (state.cursor !== state.selected) result.cursor = dayText(state.cursor);
  if (state.view === 'continuous') {
    result.spans = state.monthSpans().map(span => [monthText(span.month), span.row, span.rows]);
  }
  return result;
}

function open({ view, today }) {
  const state = new CalendarState(day(today));
  state.setView(view);
  return state;
}

test('the website’s calendar shows what the app’s shows', () => {
  assert.ok(vectors.opened.length >= 40);
  for (const example of vectors.opened) {
    assert.deepEqual(screen(open(example)), example.shows, `${example.view} ${example.today}`);
  }
});

test('the website’s calendar moves as the app’s does', () => {
  assert.ok(vectors.walks.length >= 7);
  for (const walk of vectors.walks) {
    const state = open(walk);
    for (const [index, step] of walk.steps.entries()) {
      const [kind, argument, date] = step.do.split(' ');
      if (kind === 'select') state.select(day(argument));
      else if (kind === 'browse') state.browse(Number(argument));
      else if (kind === 'today' && date) state.setToday(day(date));
      else if (kind === 'view') state.setView(argument);
      else state.apply(kind);
      assert.deepEqual(screen(state), step.shows, `${walk.view} ${walk.today}, step ${index}: ${step.do}`);
    }
  }
});

test('a selection on today follows it past midnight, another stays', () => {
  const state = new CalendarState(day('2026-12-31'));
  state.setToday(day('2027-01-01'));
  assert.deepEqual([dayText(state.selected), state.shown], ['2027-01-01', monthOf(day('2027-01-01'))]);
  state.select(day('2026-12-24'));
  state.setToday(day('2027-01-02'));
  assert.equal(dayText(state.selected), '2026-12-24');
});

test('the range and the ISO week are the app’s', () => {
  assert.ok(inRange(MIN_DAY) && inRange(MAX_DAY));
  assert.ok(!inRange(MIN_DAY - 1) && !inRange(MAX_DAY + 1));
  assert.deepEqual(isoWeek(day('2027-01-01')), { year: 2026, week: 53 });
  assert.deepEqual(isoWeek(day('2025-12-29')), { year: 2026, week: 1 });
});

// The app's own sizes, which its tests in calendar.rs hold to.
test('the calendar is as large as the app’s in every view and spacing', () => {
  const sizes = {
    month: [[280, 298], [302, 344], [392, 454], [240, 262, 340]],
    continuous: [[300, 402], [326, 464], [422, 614], [260, 286, 370]],
    stacked: [[280, 468], [302, 542], [392, 716], [240, 262, 340]],
    side_by_side: [[840, 298], [906, 344], [1176, 454], [720, 786, 1020]],
  };
  for (const [view, rows] of Object.entries(sizes)) {
    SPACINGS.forEach((spacing, at) => {
      const all = { view, spacing, weekNumbers: true, todayButton: true, selectedDay: true };
      const { width, height } = calendarLayout(all);
      assert.deepEqual([width, height], rows[at], `${view} ${spacing}`);
      const narrow = calendarLayout({ ...all, weekNumbers: false });
      assert.deepEqual([narrow.width, narrow.height], [rows[3][at], height], `${view} ${spacing} without week numbers`);
      const bare = calendarLayout({ ...all, todayButton: false, selectedDay: false });
      assert.ok(bare.height < height && bare.footerLine === undefined);
    });
  }
});

test('a picked day is written as the app writes it', () => {
  const date = new Date(2026, 9, 13, 12);
  assert.deepEqual(renderDay('%H:%M\n%g%V.%u', date), ['2642.2']);
  assert.deepEqual(renderDay('%H:%M', date), ['2642.2']);
  assert.deepEqual(renderDay('%%H %d\n%S %d', date), ['%H 13']);
  assert.deepEqual(renderDay('Week %V\n%A', date), ['Week 42', 'Tuesday']);
  assert.deepEqual(renderDay('Hello', date), ['2642.2']);
});
