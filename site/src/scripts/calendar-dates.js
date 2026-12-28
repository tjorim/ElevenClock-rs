// Which days, weeks and months the calendar shows, without any DOM: the same
// rules as CalendarState in crates/clock-core/src/calendar.rs. Both are tested
// against crates/clock-core/tests/fixtures/calendar-vectors.json.
//
// A day is a number of days since 1 January 1970, so that no time zone can move
// it. A month is `year * 12 + month`, with January as 0.

export const MIN_YEAR = 1900;
export const MAX_YEAR = 9998;
export const TALL_WEEKS = 10;
const GRID_WEEKS = 6;
const WEEKS_BEFORE = 2;
export const VIEWS = ['month', 'continuous', 'stacked', 'side_by_side'];
export const isTall = view => view === 'continuous' || view === 'stacked';

export const dayNumber = (year, month, day) => Date.UTC(year, month, day) / 86400000;
export function dayParts(day) {
  const date = new Date(day * 86400000);
  return { year: date.getUTCFullYear(), month: date.getUTCMonth(), day: date.getUTCDate() };
}
// Monday is 0.
export const weekday = day => (((day + 3) % 7) + 7) % 7;
export const monthOf = day => { const { year, month } = dayParts(day); return year * 12 + month; };
export const yearOfMonth = month => Math.floor(month / 12);
export const monthOfYear = month => month - yearOfMonth(month) * 12;
export const monthStart = month => dayNumber(yearOfMonth(month), monthOfYear(month), 1);
const daysInMonth = month => monthStart(month + 1) - monthStart(month);

export const MIN_MONTH = MIN_YEAR * 12;
export const MAX_MONTH = MAX_YEAR * 12 + 11;
export const MIN_DAY = dayNumber(MIN_YEAR, 0, 1);
export const MAX_DAY = dayNumber(MAX_YEAR, 11, 31);
const clampDay = day => Math.min(Math.max(day, MIN_DAY), MAX_DAY);
const clampMonth = month => Math.min(Math.max(month, MIN_MONTH), MAX_MONTH);
export const inRange = day => day >= MIN_DAY && day <= MAX_DAY;
export const weekStart = day => day - weekday(day);

// ISO 8601: a week belongs to the year of its Thursday.
export function isoWeek(day) {
  const thursday = weekStart(day) + 3;
  const { year } = dayParts(thursday);
  return { year, week: Math.floor((thursday - dayNumber(year, 0, 1)) / 7) + 1 };
}

// How many weeks hold a day of the month: 4, 5 or 6.
const weeksOf = month => Math.ceil((weekday(monthStart(month)) + daysInMonth(month)) / 7);

export class CalendarState {
  constructor(today) {
    this.today = clampDay(today);
    this.view = 'month';
    this.selected = this.today;
    // Side by side, the first month on screen; otherwise the current one.
    this.first = monthOf(this.today);
    // The current month: the selected day's, or the one browsed to.
    this.shown = this.first;
  }

  // The day the keyboard is on: the selected one or, in another month, the same
  // day of that month.
  get cursor() {
    if (monthOf(this.selected) === this.shown) return this.selected;
    return monthStart(this.shown) + Math.min(dayParts(this.selected).day, daysInMonth(this.shown)) - 1;
  }
  get span() { return this.view === 'side_by_side' ? 3 : 1; }
  get grids() { return this.view === 'stacked' || this.view === 'side_by_side' ? 3 : 1; }

  // The month of the grid in place `slot`, from the left or the top.
  monthAt(slot) {
    if (this.view === 'stacked') return this.shown + slot - 1;
    if (this.view === 'side_by_side') return clampMonth(this.first + slot);
    return this.shown;
  }

  // Where every month has its own grid, days outside each are left blank.
  shows(day) { return this.grids === 1 || day.inMonth; }
  isDimmed(day) { return isTall(this.view) ? monthOf(day.date) !== this.shown : !day.inMonth; }

  setView(view) {
    if (view === this.view) return;
    this.view = view;
    this.center(this.shown);
  }

  center(month) {
    this.first = this.firstClamped(clampMonth(month - Math.floor(this.span / 2)));
  }

  firstClamped(first) {
    return Math.min(first, MAX_MONTH + 1 - this.span);
  }

  rowsOf(slot) {
    const month = this.monthAt(slot);
    const start = weekStart(monthStart(month));
    if (this.view === 'continuous') return { month, start: start - WEEKS_BEFORE * 7, rows: TALL_WEEKS };
    if (this.view !== 'stacked') return { month, start, rows: GRID_WEEKS };
    // The current month whole; what is left of the ten rows is the end of the
    // month before, which gets the odd one, and the start of the month after.
    const rest = TALL_WEEKS - weeksOf(this.shown);
    if (slot === 0) {
      const rows = Math.ceil(rest / 2);
      return { month, start: start + (weeksOf(month) - rows) * 7, rows };
    }
    return { month, start, rows: slot === 1 ? weeksOf(month) : Math.floor(rest / 2) };
  }

  gridAt(slot) {
    const { month, start, rows } = this.rowsOf(slot);
    const weeks = Array.from({ length: rows }, (_, row) => {
      const first = start + row * 7;
      return {
        week: isoWeek(first).week,
        days: Array.from({ length: 7 }, (_, col) => {
          const date = first + col;
          return { date, inMonth: monthOf(date) === month, inRange: inRange(date) };
        }),
      };
    });
    return { month, weeks };
  }

  // The months that the rows of the continuous view go with, from the top.
  monthSpans() {
    const spans = [];
    this.gridAt(0).weeks.forEach((week, row) => {
      const month = monthOf(week.days[3].date);
      const last = spans.at(-1);
      if (last?.month === month) last.rows++;
      else spans.push({ month, row, rows: 1 });
    });
    return spans;
  }

  // Each of these returns whether anything changed.
  select(date) {
    const target = clampDay(date);
    const month = monthOf(target);
    const { selected, first, shown } = this;
    this.selected = target;
    this.shown = month;
    if (month < this.first) this.first = month;
    else if (month > clampMonth(this.first + this.span - 1)) this.first = clampMonth(month + 1 - this.span);
    return selected !== this.selected || first !== this.first || shown !== this.shown;
  }

  // Shows other months and leaves the selected day alone. Side by side, the
  // current month is the one closest to that day.
  browse(months) {
    const { first, shown } = this;
    this.first = this.firstClamped(clampMonth(first + months));
    const last = clampMonth(this.first + this.span - 1);
    this.shown = Math.min(Math.max(monthOf(this.selected), this.first), last);
    return first !== this.first || shown !== this.shown;
  }

  shiftMonths(months) {
    const target = clampMonth(this.shown + months);
    const { day } = dayParts(this.cursor);
    const first = this.first;
    this.first = this.firstClamped(clampMonth(first + months));
    const changed = this.select(monthStart(target) + Math.min(day, daysInMonth(target)) - 1);
    return changed || this.first !== first;
  }

  apply(move) {
    switch (move) {
      case 'prev-day': return this.select(this.cursor - 1);
      case 'next-day': return this.select(this.cursor + 1);
      case 'prev-week': return this.select(this.cursor - 7);
      case 'next-week': return this.select(this.cursor + 7);
      case 'start-of-week': return this.select(weekStart(this.cursor));
      case 'end-of-week': return this.select(weekStart(this.cursor) + 6);
      case 'prev-month': return this.shiftMonths(-1);
      case 'next-month': return this.shiftMonths(1);
      case 'prev-year': return this.shiftMonths(-12);
      case 'next-year': return this.shiftMonths(12);
      case 'today': {
        const month = monthOf(this.today);
        const away = month < this.first || month > clampMonth(this.first + this.span - 1);
        if (away) this.center(month);
        return this.select(this.today) || away;
      }
      default: throw Error(`unknown move ${move}`);
    }
  }

  // Midnight: a selection still on the old today follows it, without leaving a
  // month that was browsed to.
  setToday(today) {
    const follow = this.selected === this.today;
    const browsing = monthOf(this.selected) !== this.shown;
    this.today = clampDay(today);
    if (follow && browsing) this.selected = this.today;
    else if (follow) this.select(this.today);
  }
}
