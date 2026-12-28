// Draws the calendar and takes its keys, clicks and wheel, as the app's pop-up
// does (crates/clock-windows/src/calendar.rs, calendar/native.rs and tree.rs).
// Dates come from calendar-dates.js, places from calendar-layout.js.
import { CalendarState, isTall, dayNumber, dayParts, isoWeek, monthOfYear, yearOfMonth, weekday } from './calendar-dates.js';
import { calendarLayout, METRICS } from './calendar-layout.js';
import { DAYS, MONTHS, renderDay } from './format.js';

const monthTitle = month => `${MONTHS[monthOfYear(month)]} ${yearOfMonth(month)}`;
const localDate = day => {
  const { year, month, day: date } = dayParts(day);
  return new Date(year, month, date, 12);
};
export const todayNumber = (now = new Date()) => dayNumber(now.getFullYear(), now.getMonth(), now.getDate());

// The colors, font and corners of a calendar element. `colors` has the seven of
// a theme file and the two derived ones.
export function paintLook(element, { colors, font, radius }) {
  for (const [name, value] of Object.entries(colors)) element.style.setProperty(`--cal-${name.replace('_', '-')}`, value);
  element.classList.toggle('cal-outline-hover', colors.hover.toUpperCase() === colors.background.toUpperCase());
  const corners = radius ?? 4;
  element.style.setProperty('--cal-radius', `${corners}px`);
  // Today's ring is drawn around its radius, so its outside is a pixel rounder;
  // a square corner stays square.
  element.style.setProperty('--cal-ring-radius', `${corners && corners + 1}px`);
  element.style.fontFamily = font;
}

function create(tag, className, text) {
  const element = document.createElement(tag);
  if (className) element.className = className;
  if (text !== undefined) element.textContent = text;
  return element;
}
function place(element, { x, y, w, h }) {
  Object.assign(element.style, { left: `${x}px`, top: `${y}px`, width: `${w}px`, height: `${h}px` });
  return element;
}
function button(className, text) {
  const element = create('button', className, text);
  element.type = 'button';
  return element;
}

// Turns the wheel into months, as MonthWheel in the app does: each notch of a mouse
// is one, and so is a whole swipe on a touchpad, which sends many small parts and
// goes on after the fingers have left it. The size of a notch depends on the browser
// and the system.
const WHEEL = { pixels: 100, lines: 3, smallestNotch: 50, largestNotch: 200, swipe: 50, pause: 150 };

export function createWheel() {
  let part = 0, last = -Infinity, moved = null, direction = 0;
  // Months to move for one event: negative for earlier ones.
  return event => {
    const delta = event.deltaMode === 0 ? event.deltaY : event.deltaY * WHEEL.pixels / (event.deltaMode === 1 ? WHEEL.lines : 1);
    if (!delta) return 0;
    const size = Math.abs(delta), sign = Math.sign(delta), now = event.timeStamp;
    const swiping = now - last < WHEEL.pause;
    // Where the browser tells, a notch is 120.
    if (!swiping && size >= WHEEL.smallestNotch && (event.wheelDeltaY ?? 0) % 120 === 0) {
      part = 0;
      moved = null;
      return size < WHEEL.largestNotch ? sign : Math.trunc(delta / WHEEL.pixels);
    }
    last = now;
    if (sign !== direction) {
      direction = sign;
      part = 0;
      moved = null;
    }
    // What coasts only gets slower: a clear rise is the next swipe. The fingers may
    // still be gaining speed right after the month moved.
    if (moved && swiping && (now - moved.at < WHEEL.pause || size < moved.least * 3 + 10)) {
      moved.least = Math.min(moved.least, size);
      return 0;
    }
    moved = null;
    part += delta;
    if (Math.abs(part) < WHEEL.swipe) return 0;
    part = 0;
    moved = { at: now, least: size };
    return sign;
  };
}

// `root` gets the pop-up; `stage` is the box it must fit in.
export function createCalendar(root, { stage, today = todayNumber(), format, options } = {}) {
  const state = new CalendarState(today);
  let settings = { view: 'month', spacing: 'comfortable', weekNumbers: true, todayButton: true, selectedDay: true, ...options };
  state.setView(settings.view);
  let layout, copied, shownText, zoom = 1;

  root.classList.add('cal');
  root.setAttribute('role', 'group');
  root.setAttribute('aria-label', 'Calendar');
  const titles = [0, 1, 2].map(() => create('div', 'cal-title'));
  const previous = button('cal-button cal-nav'), next = button('cal-button cal-nav');
  for (const [element, label, glyph] of [[previous, 'Previous month', '‹'], [next, 'Next month', '›']]) {
    element.setAttribute('aria-label', label);
    const arrow = create('span', 'cal-arrow', glyph);
    arrow.setAttribute('aria-hidden', 'true');
    element.append(arrow);
  }
  const body = create('div', 'cal-body');
  const footerLine = create('div', 'cal-line cal-footer-line');
  const todayButton = button('cal-button cal-today-button', 'Today');
  const value = create('div', 'cal-value');
  const copy = button('cal-button cal-copy', 'Copy');
  const status = create('div', 'visually-hidden');
  status.setAttribute('role', 'status');
  const announce = create('div', 'visually-hidden');
  announce.setAttribute('role', 'status');
  root.replaceChildren(...titles, previous, next, body, footerLine, todayButton, value, copy, status, announce);

  const gridHasFocus = () => body.contains(document.activeElement);
  // Of the day the keyboard is on.
  const cursorButton = () => body.querySelector('button[tabindex="0"]');

  function dayName(day) {
    const { year, month, day: date } = dayParts(day);
    let name = `${DAYS[weekday(day)]} ${date} ${MONTHS[month]} ${year}`;
    if (settings.weekNumbers) name += `, week ${isoWeek(day).week}`;
    return day === state.today ? `${name}, today` : name;
  }

  function dayCell(cell, col) {
    const holder = create('div', 'cal-cell');
    holder.setAttribute('role', 'gridcell');
    place(holder, { x: layout.weekWidth + layout.weekGap + col * METRICS[settings.spacing].dayWidth, y: 0, w: METRICS[settings.spacing].dayWidth, h: METRICS[settings.spacing].dayHeight });
    if (!state.shows(cell)) return holder;
    const day = button('cal-day', String(dayParts(cell.date).day));
    const selected = cell.date === state.selected;
    day.dataset.day = cell.date;
    day.tabIndex = cell.date === state.cursor ? 0 : -1;
    day.disabled = !cell.inRange;
    day.setAttribute('aria-label', dayName(cell.date));
    holder.setAttribute('aria-selected', String(selected));
    // Among another month's days it is only outlined.
    day.classList.toggle('cal-selected', selected && !state.isDimmed(cell));
    day.classList.toggle('cal-chosen', selected && state.isDimmed(cell));
    day.classList.toggle('cal-today', cell.date === state.today);
    day.classList.toggle('cal-muted', state.isDimmed(cell));
    holder.append(day);
    return holder;
  }

  // Where each month starts in the continuous view, along the cell edges.
  function step(holder, cell, col, first) {
    const { day } = dayParts(cell.date);
    if (day > 7 || cell.date - day + 1 < first) return;
    holder.classList.add('cal-step-top');
    if (day === 1 && col > 0) holder.classList.add('cal-step-left');
  }

  function weekdayRow(x, y) {
    const m = METRICS[settings.spacing];
    const row = place(create('div', 'cal-row cal-weekdays'), { x, y, w: layout.weekWidth + layout.weekGap + m.dayWidth * 7, h: m.weekdayHeight });
    row.setAttribute('role', 'row');
    const header = (text, label, left, width, className) => {
      const element = place(create('div', className, text), { x: left, y: 0, w: width, h: m.weekdayHeight });
      element.setAttribute('role', 'columnheader');
      element.setAttribute('aria-label', label);
      row.append(element);
    };
    if (settings.weekNumbers) header('Wk', 'Week', 0, layout.weekWidth, 'cal-caption cal-week');
    DAYS.forEach((name, col) => header(name.slice(0, 2), name, layout.weekWidth + layout.weekGap + col * m.dayWidth, m.dayWidth, 'cal-caption cal-weekday'));
    return row;
  }

  function weekRow(week, y, width) {
    const m = METRICS[settings.spacing];
    const row = place(create('div', 'cal-row cal-week-row'), { x: 0, y, w: width, h: m.dayHeight });
    row.setAttribute('role', 'row');
    if (settings.weekNumbers) {
      const number = place(create('div', 'cal-caption cal-week', String(week.week).padStart(2, '0')), { x: 0, y: 0, w: layout.weekWidth, h: m.dayHeight });
      number.setAttribute('role', 'rowheader');
      number.setAttribute('aria-label', `Week ${week.week}`);
      row.append(number);
    }
    return row;
  }

  // The grids, one per month side by side and stacked, with what goes with them.
  function drawBody() {
    const m = METRICS[settings.spacing];
    const width = layout.weekWidth + layout.weekGap + m.dayWidth * 7;
    const stacked = settings.view === 'stacked';
    const parts = [];
    // Stacked months have one row of weekday names, above them all.
    if (stacked) {
      const shared = weekdayRow(layout.weekLeft, layout.weekdayTop);
      shared.setAttribute('aria-hidden', 'true');
      for (const element of [shared, ...shared.children]) element.removeAttribute('role');
      parts.push(shared);
    }
    if (settings.view === 'continuous') parts.push(...strip());
    let top = layout.gridTop;
    for (let slot = 0; slot < state.grids; slot++) {
      const { month, weeks } = state.gridAt(slot);
      const x = layout.weekLeft + layout.pitch * slot;
      if (stacked) {
        const heading = place(create('div', 'cal-heading'), { x: layout.title.x, y: top, w: layout.next.x + layout.next.w - layout.title.x, h: layout.headingHeight });
        heading.classList.toggle('cal-current', month === state.shown);
        heading.setAttribute('aria-hidden', 'true');
        heading.append(create('span', '', monthTitle(month)));
        top += layout.headingHeight;
        parts.push(heading);
      }
      const gridTop = stacked ? top : layout.weekdayTop;
      const rowsTop = stacked ? 0 : layout.gridTop - layout.weekdayTop;
      const grid = place(create('div', 'cal-grid'), { x, y: gridTop, w: width, h: rowsTop + weeks.length * m.dayHeight });
      grid.setAttribute('role', 'grid');
      grid.setAttribute('aria-label', monthTitle(month));
      const header = weekdayRow(0, 0);
      // Stacked, a grid's own column headers are for screen readers only.
      if (stacked) header.classList.add('visually-hidden');
      grid.append(header);
      weeks.forEach((week, index) => {
        // In a month's own grid, a row can hold nothing of it.
        if (!week.days.some(cell => state.shows(cell))) return;
        const row = weekRow(week, rowsTop + index * m.dayHeight, width);
        week.days.forEach((cell, col) => {
          const holder = dayCell(cell, col);
          if (settings.view === 'continuous') step(holder, cell, col, weeks[0].days[0].date);
          row.append(holder);
        });
        grid.append(row);
      });
      parts.push(grid);
      // The line beside the week numbers, also past the rows with nothing.
      if (settings.weekNumbers) {
        const line = (y, h) => place(create('div', 'cal-line'), { x: x + layout.weekWidth + layout.weekGap / 2, y, w: 1, h });
        if (!stacked) parts.push(line(layout.weekdayTop, layout.gridBottom - layout.weekdayTop));
        else {
          if (slot === 0) parts.push(line(layout.weekdayTop, m.weekdayHeight));
          parts.push(line(top, weeks.length * m.dayHeight));
        }
      }
      if (stacked) top += weeks.length * m.dayHeight;
    }
    body.replaceChildren(...parts);
  }

  // The months beside the continuous view's weeks, read from the bottom up.
  function strip() {
    const m = METRICS[settings.spacing];
    const context = document.createElement('canvas').getContext('2d');
    const size = m.caption * 4 / 3;
    return state.monthSpans().map(span => {
      const box = { x: layout.strip.x, y: layout.strip.y + span.row * m.dayHeight + 2, w: layout.strip.w, h: span.rows * m.dayHeight - 4 };
      const segment = place(create('div', 'cal-span'), box);
      const current = span.month === state.shown;
      segment.classList.toggle('cal-current', current);
      const full = monthTitle(span.month);
      // The short name where the full one does not fit; January has its year.
      context.font = `${current ? 700 : 400} ${size}px ${getComputedStyle(root).fontFamily}`;
      const short = MONTHS[monthOfYear(span.month)].slice(0, 3);
      const label = context.measureText(full).width <= box.h ? full
        : monthOfYear(span.month) === 0 ? `${short} ${yearOfMonth(span.month)}` : short;
      const visible = create('span', 'cal-span-label', label);
      visible.setAttribute('aria-hidden', 'true');
      segment.append(create('span', 'visually-hidden', full), visible);
      return segment;
    });
  }

  const dayText = () => renderDay(format, localDate(state.selected)).join('\n');

  function drawFooter() {
    const text = dayText();
    // What was said about a copy goes with the day and the text it was about.
    if (text !== shownText?.text || state.selected !== shownText.day) copied = undefined;
    shownText = { day: state.selected, text };
    const failed = copied === false ? 'Copying failed.\nSelect the day’s text and copy it yourself.' : '';
    const lines = (failed || text).split('\n');
    // Two lines are shown; Copy takes them all.
    const shown = lines.slice(0, 2);
    if (lines.length > 2) shown[1] += ' …';
    value.replaceChildren(...shown.map(line => create('div', '', line)));
    value.classList.toggle('cal-value-failed', copied === false);
    copy.textContent = copied ? 'Copied' : 'Copy';
    status.textContent = copied ? 'Copied to the clipboard.' : failed.replaceAll('\n', ' ');
  }

  function drawTitles() {
    const sideBySide = settings.view === 'side_by_side';
    titles.forEach((title, slot) => {
      title.hidden = slot > 0 && !sideBySide;
      const month = sideBySide ? state.monthAt(slot) : state.shown;
      // Without the selected day, a failed copy is said in place of the month.
      const failed = copied === false && !settings.selectedDay && month === state.shown;
      title.classList.toggle('cal-value-failed', failed);
      title.textContent = failed ? 'Copying failed.' : monthTitle(month);
      place(title, { ...layout.title, x: layout.title.x + layout.pitch * slot });
    });
  }

  function draw() {
    layout = calendarLayout(settings);
    const m = METRICS[settings.spacing];
    root.style.width = `${layout.width}px`;
    root.style.height = `${layout.height}px`;
    for (const name of ['header', 'button', 'day', 'caption']) root.style.setProperty(`--pt-${name}`, `${m[name]}pt`);
    root.style.setProperty('--cal-bar-width', `${Math.max(Math.floor(m.dayWidth * 36 / 100), 6)}px`);
    root.style.setProperty('--cal-bar-gap', `${m.todayBarBorders}px`);
    root.style.setProperty('--cal-week-width', `${layout.weekWidth}px`);
    root.style.setProperty('--cal-week-gap', `${layout.weekGap}px`);
    root.classList.toggle('cal-tall', isTall(settings.view));
    place(previous, layout.prev);
    place(next, layout.next);
    todayButton.hidden = !layout.today;
    if (layout.today) place(todayButton, layout.today);
    value.hidden = copy.hidden = !layout.value;
    if (layout.value) { place(value, layout.value); place(copy, layout.copy); }
    value.style.lineHeight = `${layout.value ? Math.floor(layout.value.h / 2) : 16}px`;
    footerLine.hidden = layout.footerLine === undefined;
    if (!footerLine.hidden) place(footerLine, { x: layout.left, y: layout.footerLine, w: layout.right - layout.left, h: 1 });
    drawBody();
    drawFooter();
    drawTitles();
    fit();
  }

  // Scaled down to fit the stage, but not so far that a day gets smaller than
  // 24 pixels; a stage that is still too narrow scrolls sideways.
  const scaleFor = width => {
    if (!stage?.clientWidth) return 1;
    const smallest = 24 / METRICS[settings.spacing].dayHeight;
    return Math.min(1, Math.max((stage.clientWidth - 2 * parseFloat(getComputedStyle(stage).paddingLeft || 0)) / width, Math.min(smallest, 1)));
  };
  function fit() {
    zoom = scaleFor(layout.width);
    root.style.zoom = zoom;
    if (!stage) return;
    // Room for the tallest view, so that changing the view moves nothing else.
    const tallest = calendarLayout({ ...settings, view: 'stacked', todayButton: true, selectedDay: true });
    stage.style.setProperty('--stage-height', `${Math.ceil(tallest.height * scaleFor(tallest.width))}px`);
    const scrolls = stage.scrollWidth > stage.clientWidth;
    if (scrolls) stage.setAttribute('tabindex', '0');
    else stage.removeAttribute('tabindex');
  }
  // Where the stage scrolls, the day the keyboard is on stays in sight.
  function reveal() {
    const day = cursorButton();
    if (!stage || !day || stage.scrollWidth <= stage.clientWidth) return;
    const box = day.getBoundingClientRect(), view = stage.getBoundingClientRect();
    if (box.left < view.left || box.right > view.right) stage.scrollLeft += box.left - view.left - (view.width - box.width) / 2;
  }

  // Draw after a change of the state, keeping the keyboard where it was.
  function changed({ focusDay = gridHasFocus(), month = state.shown } = {}) {
    draw();
    if (focusDay) cursorButton()?.focus({ preventScroll: true });
    // A move on the grid is the newly focused day; else the month is said.
    if (!focusDay && month !== state.shown) announce.textContent = monthTitle(state.shown);
    reveal();
  }
  function move(action, how = {}) {
    const month = state.shown;
    if (!state.apply(action)) return false;
    changed({ month, ...how });
    return true;
  }
  function browse(months, focusDay = false) {
    const month = state.shown;
    if (state.browse(months)) changed({ month, focusDay });
  }

  async function copyDay() {
    const taken = { day: state.selected, text: dayText() };
    let ok = true;
    try { await navigator.clipboard.writeText(taken.text); }
    catch { ok = false; }
    if (taken.day !== state.selected || taken.text !== dayText()) return;
    copied = ok;
    status.textContent = '';
    drawFooter();
    drawTitles();
  }

  previous.addEventListener('click', () => browse(-1));
  next.addEventListener('click', () => browse(1));
  todayButton.addEventListener('click', () => move('today', { focusDay: false }));
  copy.addEventListener('click', copyDay);
  body.addEventListener('click', event => {
    const day = event.target.closest('button[data-day]');
    if (!day) return;
    const month = state.shown;
    if (state.select(Number(day.dataset.day))) changed({ focusDay: true, month });
    else day.focus({ preventScroll: true });
  });
  body.addEventListener('keydown', event => {
    if (event.altKey || event.metaKey) return;
    const year = event.shiftKey || event.ctrlKey;
    const action = {
      ArrowLeft: 'prev-day', ArrowRight: 'next-day', ArrowUp: 'prev-week', ArrowDown: 'next-week',
      Home: 'start-of-week', End: 'end-of-week',
      PageUp: year ? 'prev-year' : 'prev-month', PageDown: year ? 'next-year' : 'next-month',
    }[event.key];
    if (!action) return;
    event.preventDefault();
    move(action, { focusDay: true });
  });
  root.addEventListener('keydown', event => {
    if (event.altKey) return;
    const key = event.key.toLowerCase();
    if (key === 't' && !event.ctrlKey && !event.metaKey) {
      event.preventDefault();
      move('today');
    } else if (key === 'c' && (event.ctrlKey || event.metaKey) && !event.shiftKey && window.getSelection().isCollapsed) {
      event.preventDefault();
      if (!event.repeat) copyDay();
    }
  });

  // One notch or swipe over the calendar moves one month. A scroll of the page that only
  // passes over it stays with the page.
  const turn = createWheel();
  let pageScrolled = -Infinity;
  document.addEventListener('wheel', event => {
    const gesture = event.timeStamp - pageScrolled < 200;
    if (!root.contains(event.target) || gesture) pageScrolled = event.timeStamp;
  }, { capture: true, passive: true });
  root.addEventListener('wheel', event => {
    // Zooming and sideways scrolling are not for the calendar.
    if (event.ctrlKey || Math.abs(event.deltaX) > Math.abs(event.deltaY) || pageScrolled === event.timeStamp) return;
    event.preventDefault();
    const months = turn(event);
    if (months) browse(months, gridHasFocus());
  }, { passive: false });

  if (stage && window.ResizeObserver) {
    let width = 0;
    new ResizeObserver(() => {
      if (stage.clientWidth === width) return;
      width = stage.clientWidth;
      fit();
    }).observe(stage);
  }
  draw();

  return {
    state,
    setOptions(next) {
      settings = { ...settings, ...next };
      state.setView(settings.view);
      draw();
      reveal();
    },
    setFormat(next) {
      format = next;
      drawFooter();
      drawTitles();
    },
    setToday(day) {
      if (day === state.today) return;
      state.setToday(day);
      changed();
    },
    paint: look => {
      paintLook(root, look);
      // Another font can change which month names fit.
      if (settings.view === 'continuous') { const focus = gridHasFocus(); draw(); if (focus) selectedButton()?.focus({ preventScroll: true }); }
    },
  };
}
