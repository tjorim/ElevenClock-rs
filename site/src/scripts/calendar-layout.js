// Where everything in the calendar is, in pixels at 100% scaling, without any
// DOM: CalendarLayout in crates/clock-windows/src/calendar.rs.
import { isTall, TALL_WEEKS } from './calendar-dates.js';

export const SPACINGS = ['compact', 'comfortable', 'large'];

// Sizes and text sizes (in pt) of each spacing.
const comfortable = {
  header: 11, button: 10, day: 9, caption: 8,
  padding: 12, headerHeight: 32, navButton: 28, navGap: 4, headerGap: 8,
  weekWidth: 32, weekGap: 8, dayWidth: 34, dayHeight: 30, weekdayHeight: 24, weekdayGap: 4,
  footerGap: 8, footerHeight: 28, todayWidth: 76, dayRowGap: 4, dayRowHeight: 32,
  copyWidth: 64, copyGap: 8, todayBarBorders: 2, stripWidth: 18, stripGap: 6, headingHeight: 26,
};
export const METRICS = {
  compact: {
    ...comfortable,
    padding: 8, navButton: 24, headerGap: 4, dayWidth: 32, dayHeight: 26, weekdayHeight: 20,
    weekdayGap: 2, footerHeight: 24, todayWidth: 72, copyWidth: 56, copyGap: 6,
    todayBarBorders: 1, stripWidth: 16, stripGap: 4, headingHeight: 22,
  },
  comfortable,
  large: {
    header: 14, button: 13, day: 12, caption: 11,
    padding: 16, headerHeight: 44, navButton: 36, navGap: 6, headerGap: 8,
    weekWidth: 42, weekGap: 10, dayWidth: 44, dayHeight: 40, weekdayHeight: 30, weekdayGap: 4,
    footerGap: 10, footerHeight: 36, todayWidth: 96, dayRowGap: 6, dayRowHeight: 44,
    copyWidth: 80, copyGap: 10, todayBarBorders: 3, stripWidth: 24, stripGap: 6, headingHeight: 34,
  },
};

const rect = (x, y, w, h) => ({ x, y, w, h });

// `options`: { view, spacing, weekNumbers, todayButton, selectedDay }.
export function calendarLayout({ view, spacing, weekNumbers, todayButton, selectedDay }) {
  const m = METRICS[spacing];
  const weekWidth = weekNumbers ? m.weekWidth : 0, weekGap = weekNumbers ? m.weekGap : 0;
  const continuous = view === 'continuous';
  const stripWidth = continuous ? m.stripWidth : 0, column = continuous ? m.stripWidth + m.stripGap : 0;
  const headingHeight = view === 'stacked' ? m.headingHeight : 0;
  const rows = isTall(view) ? TALL_WEEKS : 6;

  const contentWidth = column + weekWidth + weekGap + m.dayWidth * 7;
  // Months stand side by side, two margins apart.
  const pitch = view === 'side_by_side' ? contentWidth + m.padding * 2 : 0;
  const further = pitch * 2;
  const width = m.padding * 2 + contentWidth + further;
  const left = m.padding, right = m.padding + contentWidth + further;

  const headerTop = m.padding;
  const navTop = headerTop + (m.headerHeight - m.navButton) / 2;
  const next = rect(right - m.navButton, navTop, m.navButton, m.navButton);
  const prev = rect(next.x - m.navGap - m.navButton, navTop, m.navButton, m.navButton);
  const title = rect(left, headerTop, Math.max(prev.x - further - m.navGap - left, 1), m.headerHeight);

  const weekdayTop = headerTop + m.headerHeight + m.headerGap;
  const gridTop = weekdayTop + m.weekdayHeight + m.weekdayGap;
  const gridBottom = gridTop + m.dayHeight * rows + headingHeight * 3;

  const footerTop = gridBottom + m.footerGap;
  let bottom = gridBottom;
  let today, value, copy;
  if (todayButton) {
    today = rect(right - m.todayWidth, footerTop, m.todayWidth, m.footerHeight);
    bottom = footerTop + m.footerHeight;
  }
  if (selectedDay) {
    const top = today ? bottom + m.dayRowGap : footerTop;
    copy = rect(right - m.copyWidth, top + (m.dayRowHeight - m.footerHeight) / 2, m.copyWidth, m.footerHeight);
    value = rect(left, top, copy.x - m.copyGap - left, m.dayRowHeight);
    bottom = top + m.dayRowHeight;
  }

  return {
    width, height: bottom + m.padding, left, right, pitch, title, prev, next,
    // Of the leftmost month: the strip, the week numbers and the days.
    strip: continuous ? rect(left, gridTop, stripWidth, gridBottom - gridTop) : undefined,
    weekLeft: left + column, weekWidth, weekGap, daysLeft: left + column + weekWidth + weekGap,
    weekdayTop, gridTop, gridBottom, headingHeight,
    footerLine: bottom > gridBottom ? gridBottom + m.footerGap / 2 : undefined,
    today, value, copy,
  };
}
