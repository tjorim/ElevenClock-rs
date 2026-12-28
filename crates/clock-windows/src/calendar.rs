//! Calendar pop-up: its named color set, DPI-scaled layout, hit testing,
//! placement beside an anchor rectangle inside a work area, keyboard/mouse
//! interaction rules, and (on Windows) the DirectWrite/Direct2D pop-up window.
//!
//! Everything in this file is portable and tested on any host. The native
//! Direct2D/Win32 window and drawing surface live in `calendar/native.rs`.
//! What a screen reader is told is modelled in [`tree`] and served on Windows by
//! `calendar/provider.rs`.
pub mod themes;
pub mod tree;

pub use crate::ui::ClientRect;
use crate::{
    render::{BASE_DPI, PixelSize, scale_dip},
    support::{Clipboard, ClipboardError, ClipboardFault},
    theme::{Rgb, SystemAppearance},
    ui::Wheel,
};
use clock_core::{
    CalendarOptions, CalendarSpacing, CalendarView, CompiledFormat, DateNames, Names, PhysicalRect,
    calendar::{
        CalendarMove, CalendarState, DAYS_PER_WEEK, GRID_WEEKS, MAX_MONTHS, TALL_WEEKS, YearMonth,
    },
};
use std::{
    borrow::Cow,
    sync::Arc,
    time::{Duration, Instant},
};
use time::Date;

/// Default gap between the pop-up window and its anchor rectangle, in 96-DPI DIPs.
pub const POPUP_GAP_DIP: i32 = 8;

/// The sizes, in 96-DPI DIPs, of one spacing, and its text sizes.
struct Metrics {
    fonts: CalendarFonts,
    padding: i32,
    header_height: i32,
    nav_button: i32,
    nav_gap: i32,
    header_gap: i32,
    week_col_width: i32,
    week_divider_gap: i32,
    day_cell_width: i32,
    day_cell_height: i32,
    weekday_height: i32,
    weekday_gap: i32,
    footer_gap: i32,
    /// Height of the Today and Copy buttons.
    footer_height: i32,
    today_button_width: i32,
    /// Between the Today button and the selected day.
    day_row_gap: i32,
    /// Room for two lines of the selected day.
    day_row_height: i32,
    copy_button_width: i32,
    /// Between the selected day and the Copy button.
    copy_gap: i32,
    /// Borders between today's marker bar and the bottom of its cell.
    today_bar_borders: i32,
    /// The strip that names the months in the continuous view, and the gap
    /// after it.
    strip_width: i32,
    strip_gap: i32,
    /// A month's heading row in the stacked view.
    heading_height: i32,
}
const COMFORTABLE: Metrics = Metrics {
    fonts: CalendarFonts {
        header: 11,
        button: 10,
        day: 9,
        caption: 8,
    },
    padding: 12,
    header_height: 32,
    nav_button: 28,
    nav_gap: 4,
    header_gap: 8,
    week_col_width: 32,
    week_divider_gap: 8,
    day_cell_width: 34,
    day_cell_height: 30,
    weekday_height: 24,
    weekday_gap: 4,
    footer_gap: 8,
    footer_height: 28,
    today_button_width: 76,
    day_row_gap: 4,
    day_row_height: 32,
    copy_button_width: 64,
    copy_gap: 8,
    today_bar_borders: 2,
    strip_width: 18,
    strip_gap: 6,
    heading_height: 26,
};
/// Days and buttons stay at least 24 DIPs each way. The header keeps its height:
/// a failed copy is said there, on two lines, when the selected day is hidden.
const COMPACT: Metrics = Metrics {
    fonts: COMFORTABLE.fonts,
    padding: 8,
    header_height: 32,
    nav_button: 24,
    nav_gap: 4,
    header_gap: 4,
    week_col_width: 32,
    week_divider_gap: 8,
    day_cell_width: 32,
    day_cell_height: 26,
    weekday_height: 20,
    weekday_gap: 2,
    footer_gap: 8,
    footer_height: 24,
    today_button_width: 72,
    day_row_gap: 4,
    day_row_height: 32,
    copy_button_width: 56,
    copy_gap: 6,
    today_bar_borders: 1,
    strip_width: 16,
    strip_gap: 4,
    heading_height: 22,
};
/// About a third larger than comfortable, with days of at least 40 by 40 and
/// buttons at least 32 high.
const LARGE: Metrics = Metrics {
    fonts: CalendarFonts {
        header: 14,
        button: 13,
        day: 12,
        caption: 11,
    },
    padding: 16,
    header_height: 44,
    nav_button: 36,
    nav_gap: 6,
    header_gap: 8,
    week_col_width: 42,
    week_divider_gap: 10,
    day_cell_width: 44,
    day_cell_height: 40,
    weekday_height: 30,
    weekday_gap: 4,
    footer_gap: 10,
    footer_height: 36,
    today_button_width: 96,
    day_row_gap: 6,
    day_row_height: 44,
    copy_button_width: 80,
    copy_gap: 10,
    today_bar_borders: 3,
    strip_width: 24,
    strip_gap: 6,
    heading_height: 34,
};
const CORNER_RADIUS_DIP: i32 = 4;
/// How many lines of the selected day the pop-up shows.
const DAY_LINES_SHOWN: usize = 2;

/// The one named set of opaque colors the pop-up is drawn from. Drawing code uses
/// nothing else, so another theme is another value of this struct.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct CalendarColors {
    pub background: Rgb,
    pub text: Rgb,
    /// Weekday headers and the days of the neighbouring months.
    pub muted_text: Rgb,
    pub week_numbers: Rgb,
    pub today: Rgb,
    pub selected: Rgb,
    pub selected_text: Rgb,
    pub border: Rgb,
    pub hover: Rgb,
}
impl CalendarColors {
    pub const LIGHT: Self = Self {
        background: Rgb::new(243, 243, 243),
        text: Rgb::new(26, 26, 26),
        muted_text: Rgb::new(96, 96, 96),
        week_numbers: Rgb::new(96, 96, 96),
        today: Rgb::new(0, 95, 184),
        selected: Rgb::new(0, 95, 184),
        selected_text: Rgb::new(255, 255, 255),
        border: Rgb::new(204, 204, 204),
        hover: Rgb::new(229, 229, 229),
    };

    pub const DARK: Self = Self {
        background: Rgb::new(32, 32, 32),
        text: Rgb::new(255, 255, 255),
        muted_text: Rgb::new(158, 158, 158),
        week_numbers: Rgb::new(166, 166, 166),
        today: Rgb::new(96, 205, 255),
        selected: Rgb::new(96, 205, 255),
        selected_text: Rgb::new(0, 0, 0),
        border: Rgb::new(68, 68, 68),
        hover: Rgb::new(50, 50, 50),
    };

    /// The colors of *Follow Windows*: [`Self::LIGHT`] or [`Self::DARK`] with the
    /// Windows mode of the taskbar and its flyouts, so that they stay the same
    /// while wallpapers change. High contrast uses only the two system colors.
    pub fn for_windows(system: SystemAppearance) -> Self {
        match system {
            SystemAppearance::HighContrast {
                background,
                foreground,
            } => Self::high_contrast(background, foreground),
            SystemAppearance::Light => Self::LIGHT,
            // Windows shows an accent on the taskbar only in its dark mode.
            SystemAppearance::Dark | SystemAppearance::Accent { .. } => Self::DARK,
        }
    }

    const fn high_contrast(background: Rgb, foreground: Rgb) -> Self {
        Self {
            background,
            text: foreground,
            muted_text: foreground,
            week_numbers: foreground,
            today: foreground,
            selected: foreground,
            selected_text: background,
            border: foreground,
            // No third color exists to fill with: hover is drawn as an outline.
            hover: background,
        }
    }
}

/// Why the pop-up closed by itself.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CloseCause {
    /// Escape, a close request, a DPI change or a drawing failure.
    Requested,
    /// Something else took the foreground: a click elsewhere.
    FocusLost,
}

/// Point sizes of the pop-up's text.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CalendarFonts {
    pub header: u8,
    pub button: u8,
    /// Days, and the selected day in the clock format.
    pub day: u8,
    /// Weekday headers and week numbers.
    pub caption: u8,
}

const fn metrics(spacing: CalendarSpacing) -> &'static Metrics {
    match spacing {
        CalendarSpacing::Compact => &COMPACT,
        CalendarSpacing::Comfortable => &COMFORTABLE,
        CalendarSpacing::Large => &LARGE,
    }
}

/// The text sizes of `spacing`.
pub const fn calendar_fonts(spacing: CalendarSpacing) -> CalendarFonts {
    metrics(spacing).fonts
}

/// Interactive elements in the calendar pop-up.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum HitTarget {
    PrevMonth,
    NextMonth,
    Today,
    Copy,
    /// A cell of the grid in place `month`, counted from the left or the top.
    Day {
        month: usize,
        row: usize,
        col: usize,
    },
}
impl HitTarget {
    /// Whether a calendar with `options` has this at all.
    pub const fn is_shown(self, options: CalendarOptions) -> bool {
        match self {
            Self::Today => !options.hide_today,
            Self::Copy => !options.hide_selected_day,
            _ => true,
        }
    }
}

/// Physical-pixel geometry of the calendar pop-up at one monitor DPI.
///
/// The fields of a month (its title, column headers, week numbers and days) are
/// those of the leftmost one; [`Self::in_month`] places them for the others.
/// Week numbers and days are given for the first six rows of one grid at the
/// top; [`Self::week_rect`] and [`Self::day_rect`] place every row of a state's
/// grids.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CalendarLayout {
    pub dpi: u32,
    /// What this layout was made for.
    pub options: CalendarOptions,
    pub size: PixelSize,
    /// From one month's left edge to the next one's; zero with one month.
    pub month_pitch: i32,
    pub header_title: ClientRect,
    pub prev_button: ClientRect,
    pub next_button: ClientRect,
    /// The week-number column: its header, the numbers and the line beside them.
    /// All three are shown or hidden together.
    pub week_header: Option<ClientRect>,
    pub weekday_headers: [ClientRect; DAYS_PER_WEEK],
    pub week_divider: Option<ClientRect>,
    pub week_cells: Option<[ClientRect; GRID_WEEKS]>,
    pub day_cells: [[ClientRect; DAYS_PER_WEEK]; GRID_WEEKS],
    /// Where the continuous view names its months, beside all ten rows.
    pub strip: Option<ClientRect>,
    /// Height of a month's heading row in the stacked view; zero otherwise.
    pub heading_height: i32,
    /// Absent when nothing is below the grid.
    pub footer_divider_y: Option<i32>,
    pub today_button: Option<ClientRect>,
    /// The selected day in the user's format, under the footer. It and the Copy
    /// button are shown or hidden together.
    pub day_text: Option<ClientRect>,
    pub copy_button: Option<ClientRect>,
    /// Between the bottom of a day cell and today's marker bar.
    pub today_bar_gap_px: i32,
    pub border_px: i32,
    pub focus_px: i32,
    pub corner_radius_px: i32,
}
impl CalendarLayout {
    /// The default layout: comfortable, with every part.
    pub fn for_dpi(dpi: u32) -> Self {
        Self::new(dpi, CalendarOptions::default())
    }

    /// The layout for a pop-up opened beside `anchor` on a display with
    /// `work_area`. A view of more than one month is shown only where it fits in
    /// the chosen spacing. Otherwise it is one month, in the chosen spacing or
    /// the largest smaller one that fits there, and compact when none does.
    /// `options` of the result says which it is.
    pub fn fitting(
        dpi: u32,
        options: CalendarOptions,
        anchor: PhysicalRect,
        work_area: PhysicalRect,
    ) -> Self {
        if options.view != CalendarView::Month {
            let layout = Self::new(dpi, options);
            if layout.fits_beside(anchor, work_area) {
                return layout;
            }
        }
        let options = CalendarOptions {
            view: CalendarView::Month,
            ..options
        };
        CalendarSpacing::ALL
            .into_iter()
            .rev()
            .skip_while(|&spacing| spacing != options.spacing)
            .map(|spacing| Self::new(dpi, CalendarOptions { spacing, ..options }))
            .find(|layout| layout.fits_beside(anchor, work_area))
            .unwrap_or_else(|| {
                let spacing = CalendarSpacing::Compact;
                Self::new(dpi, CalendarOptions { spacing, ..options })
            })
    }

    /// Whether the whole window is inside the work area with the usual gap
    /// between it and `anchor`, where [`place_popup`] puts it.
    fn fits_beside(&self, anchor: PhysicalRect, work_area: PhysicalRect) -> bool {
        let gap = scale_dip(POPUP_GAP_DIP, self.dpi);
        let popup = place_popup(anchor, work_area, self.size, gap);
        popup.width() == self.size.width
            && popup.height() == self.size.height
            && (popup.right() <= anchor.left().saturating_sub(gap)
                || popup.left() >= anchor.right().saturating_add(gap)
                || popup.bottom() <= anchor.top().saturating_sub(gap)
                || popup.top() >= anchor.bottom().saturating_add(gap))
    }

    /// Compute all client-space regions for `dpi` (zero falls back to 96 DPI).
    pub fn new(dpi: u32, options: CalendarOptions) -> Self {
        let dpi = if dpi == 0 { BASE_DPI } else { dpi };
        let px = |dip: i32| scale_dip(dip, dpi);
        let metrics = metrics(options.spacing);

        let pad = px(metrics.padding);
        let header_h = px(metrics.header_height);
        let nav_size = px(metrics.nav_button);
        let nav_gap = px(metrics.nav_gap);
        let header_gap = px(metrics.header_gap);
        // Hidden week numbers leave no column and no line beside it.
        let (week_w, week_div_gap) = if options.hide_week_numbers {
            (0, 0)
        } else {
            (px(metrics.week_col_width), px(metrics.week_divider_gap))
        };
        let day_w = px(metrics.day_cell_width);
        let day_h = px(metrics.day_cell_height);
        let weekday_h = px(metrics.weekday_height);
        let weekday_gap = px(metrics.weekday_gap);
        let footer_gap = px(metrics.footer_gap);
        let footer_h = px(metrics.footer_height);

        let view = options.view;
        let (strip_w, strip_gap) = if view == CalendarView::Continuous {
            (px(metrics.strip_width), px(metrics.strip_gap))
        } else {
            (0, 0)
        };
        let heading_height = if view == CalendarView::Stacked {
            px(metrics.heading_height)
        } else {
            0
        };
        let rows = if view.is_tall() {
            TALL_WEEKS
        } else {
            GRID_WEEKS
        };

        let column = strip_w + strip_gap;
        let content_w = column + week_w + week_div_gap + day_w * DAYS_PER_WEEK as i32;
        // Months stand side by side, two margins apart. The buttons and the
        // footer end at the right edge of the last one.
        let (month_pitch, further) = if view == CalendarView::SideBySide {
            let pitch = content_w + pad * 2;
            (pitch, pitch * i32::from(MAX_MONTHS - 1))
        } else {
            (0, 0)
        };
        let total_w = pad * 2 + content_w + further;
        let content_left = pad;
        let content_right = pad + content_w + further;

        // Header row: month + year on the left, prev/next buttons on the right.
        let header_top = pad;
        let nav_top = header_top + (header_h - nav_size) / 2;
        let next_left = content_right - nav_size;
        let prev_left = next_left - nav_gap - nav_size;
        let next_button = ClientRect::new(next_left, nav_top, nav_size, nav_size);
        let prev_button = ClientRect::new(prev_left, nav_top, nav_size, nav_size);
        let header_title = ClientRect::new(
            content_left,
            header_top,
            (prev_left - further - nav_gap - content_left).max(1),
            header_h,
        );

        // Weekday header row + week-number column.
        let weeks_shown = !options.hide_week_numbers;
        let weekday_top = header_top + header_h + header_gap;
        let week_left = content_left + column;
        let week_header =
            weeks_shown.then(|| ClientRect::new(week_left, weekday_top, week_w, weekday_h));
        let days_left = week_left + week_w + week_div_gap;
        let weekday_headers = std::array::from_fn(|col| {
            ClientRect::new(
                days_left + col as i32 * day_w,
                weekday_top,
                day_w,
                weekday_h,
            )
        });

        // Rows of ISO week numbers and days.
        let grid_top = weekday_top + weekday_h + weekday_gap;
        let week_cells = weeks_shown.then(|| {
            std::array::from_fn(|row| {
                ClientRect::new(week_left, grid_top + row as i32 * day_h, week_w, day_h)
            })
        });
        let day_cells = std::array::from_fn(|row| {
            std::array::from_fn(|col| {
                ClientRect::new(
                    days_left + col as i32 * day_w,
                    grid_top + row as i32 * day_h,
                    day_w,
                    day_h,
                )
            })
        });
        let headings = heading_height * i32::from(MAX_MONTHS);
        let grid_bottom = grid_top + day_h * rows as i32 + headings;
        let strip = (view == CalendarView::Continuous)
            .then(|| ClientRect::new(content_left, grid_top, strip_w, grid_bottom - grid_top));

        let week_divider = weeks_shown.then(|| {
            ClientRect::new(
                week_left + week_w + week_div_gap / 2,
                weekday_top,
                px(1).max(1),
                grid_bottom - weekday_top,
            )
        });

        // Below the grid: the Today button, then the selected day and its Copy
        // button. Either can be left out, and with both the window ends here.
        let footer_top = grid_bottom + footer_gap;
        let mut bottom = grid_bottom;
        let today_button = (!options.hide_today).then(|| {
            let today_w = px(metrics.today_button_width);
            bottom = footer_top + footer_h;
            ClientRect::new(content_right - today_w, footer_top, today_w, footer_h)
        });
        let (day_text, copy_button) = if options.hide_selected_day {
            (None, None)
        } else {
            let top = if today_button.is_some() {
                bottom + px(metrics.day_row_gap)
            } else {
                footer_top
            };
            let height = px(metrics.day_row_height);
            let copy_w = px(metrics.copy_button_width);
            let copy = ClientRect::new(
                content_right - copy_w,
                top + (height - footer_h) / 2,
                copy_w,
                footer_h,
            );
            let text = ClientRect::new(
                content_left,
                top,
                copy.left - px(metrics.copy_gap) - content_left,
                height,
            );
            bottom = top + height;
            (Some(text), Some(copy))
        };
        let footer_divider_y = (bottom > grid_bottom).then_some(grid_bottom + footer_gap / 2);
        let total_h = bottom + pad;

        Self {
            dpi,
            options,
            size: PixelSize {
                width: total_w,
                height: total_h,
            },
            month_pitch,
            header_title,
            prev_button,
            next_button,
            week_header,
            weekday_headers,
            week_divider,
            week_cells,
            day_cells,
            strip,
            heading_height,
            footer_divider_y,
            today_button,
            day_text,
            copy_button,
            today_bar_gap_px: px(1).max(1) * metrics.today_bar_borders,
            border_px: px(1).max(1),
            focus_px: px(2).max(2),
            corner_radius_px: px(CORNER_RADIUS_DIP).max(2),
        }
    }

    /// The corners of a theme, in 96-DPI pixels; `None` keeps the usual ones.
    pub fn with_corners(mut self, radius_dip: Option<u8>) -> Self {
        if let Some(radius) = radius_dip {
            self.corner_radius_px = scale_dip(i32::from(radius), self.dpi);
        }
        self
    }

    /// `rect`, which is one of the leftmost month's, for the month in place
    /// `slot`.
    pub const fn in_month(&self, slot: usize, rect: ClientRect) -> ClientRect {
        let by = self.month_pitch * slot as i32;
        ClientRect {
            left: rect.left + by,
            top: rect.top,
            right: rect.right + by,
            bottom: rect.bottom,
        }
    }

    /// The top of the first row of the grid in place `slot`. Stacked, each grid
    /// follows its heading and the grids above it.
    fn grid_top(&self, state: &CalendarState, slot: usize) -> i32 {
        let first = self.day_cells[0][0];
        if self.heading_height == 0 {
            return first.top;
        }
        let above: usize = (0..slot).map(|slot| state.grid_rows(slot)).sum();
        first.top + self.heading_height * (slot as i32 + 1) + first.height() * above as i32
    }

    /// A cell of the leftmost or top grid, in row `row` of the grid in `slot`.
    fn in_row(
        &self,
        state: &CalendarState,
        slot: usize,
        row: usize,
        cell: ClientRect,
    ) -> ClientRect {
        let top = self.grid_top(state, slot) + row as i32 * cell.height();
        let cell = self.in_month(slot, cell);
        ClientRect::new(cell.left, top, cell.width(), cell.height())
    }

    /// The day cell in row `row` and column `col` of the grid in place `slot`.
    pub fn day_rect(
        &self,
        state: &CalendarState,
        slot: usize,
        row: usize,
        col: usize,
    ) -> ClientRect {
        self.in_row(state, slot, row, self.day_cells[0][col])
    }

    /// The week number of row `row` of the grid in place `slot`, if shown.
    pub fn week_rect(&self, state: &CalendarState, slot: usize, row: usize) -> Option<ClientRect> {
        self.week_cells
            .map(|cells| self.in_row(state, slot, row, cells[0]))
    }

    /// The heading row of the grid in place `slot` of the stacked view.
    pub fn heading_rect(&self, state: &CalendarState, slot: usize) -> ClientRect {
        ClientRect::new(
            self.header_title.left,
            self.grid_top(state, slot) - self.heading_height,
            self.next_button.right - self.header_title.left,
            self.heading_height,
        )
    }

    /// The part of the continuous view's strip beside `rows` rows from `row`.
    pub fn span_rect(&self, row: usize, rows: usize) -> Option<ClientRect> {
        let height = self.day_cells[0][0].height();
        self.strip.map(|strip| {
            ClientRect::new(
                strip.left,
                strip.top + row as i32 * height,
                strip.width(),
                rows as i32 * height,
            )
        })
    }

    /// Where a screen reader is told the copy status is. Without the selected
    /// day, a failed copy is shown in place of a month title: that of the
    /// selected day's month, in place `slot`.
    pub fn status_rect(&self, slot: usize) -> ClientRect {
        self.day_text
            .unwrap_or_else(|| self.in_month(slot, self.header_title))
    }

    /// The target under `(x, y)` that can be pointed at: not a blank cell
    /// beside a month.
    pub fn target_at(&self, state: &CalendarState, x: i32, y: i32) -> Option<HitTarget> {
        self.hit_test(state, x, y).filter(|target| match *target {
            // One grid alone has no blank cells.
            HitTarget::Day { month, row, col } if state.grids() > 1 => state
                .grid_at(month)
                .is_some_and(|grid| state.shows(&grid.weeks()[row].days[col])),
            _ => true,
        })
    }

    /// Return the interactive cell or button under client-space point `(x, y)`,
    /// if any.
    pub fn hit_test(&self, state: &CalendarState, x: i32, y: i32) -> Option<HitTarget> {
        if self.prev_button.contains(x, y) {
            return Some(HitTarget::PrevMonth);
        }
        if self.next_button.contains(x, y) {
            return Some(HitTarget::NextMonth);
        }
        if self.today_button.is_some_and(|rect| rect.contains(x, y)) {
            return Some(HitTarget::Today);
        }
        if self.copy_button.is_some_and(|rect| rect.contains(x, y)) {
            return Some(HitTarget::Copy);
        }
        for month in 0..state.grids() {
            let top = self.grid_top(state, month);
            for row in 0..state.grid_rows(month) {
                let col = self.day_cells[0].iter().position(|cell| {
                    let cell = self.in_month(month, *cell);
                    let top = top + row as i32 * cell.height();
                    ClientRect::new(cell.left, top, cell.width(), cell.height()).contains(x, y)
                });
                if let Some(col) = col {
                    return Some(HitTarget::Day { month, row, col });
                }
            }
        }
        None
    }
}

/// What the continuous view's strip can call a month: in full, and short for
/// where that does not fit. January always has its year.
pub fn span_labels(names: &DateNames, month: YearMonth) -> [String; 2] {
    let [full, short] = title_labels(names, month);
    [
        full,
        if month.month() == time::Month::January {
            short
        } else {
            names.month_short(month.month(), false).into()
        },
    ]
}

/// Turns the wheel into months. Each notch of a mouse is one. A precision
/// touchpad sends many small parts and goes on after the fingers have left it, so
/// there a whole swipe is one month, however far it runs.
#[derive(Clone, Copy, Debug, Default)]
pub struct MonthWheel {
    /// What is scrolled of a swipe that has not moved a month yet.
    part: i32,
    /// When the last part of a swipe came.
    last: Option<Instant>,
    /// When the swipe moved its month, and its smallest part since.
    moved: Option<(Instant, i32)>,
    direction: i32,
}
impl MonthWheel {
    /// Scrolled this far, a swipe moves its month.
    const SWIPE: i32 = Wheel::NOTCH / 2;
    /// Without parts for this long, a swipe is over.
    const PAUSE: Duration = Duration::from_millis(150);

    /// Take one message's `delta`, positive away from the user, and return the
    /// months to move: negative for earlier ones, as turning away is.
    pub fn turn(&mut self, delta: i32, now: Instant) -> i32 {
        if delta == 0 {
            return 0;
        }
        let since = |then| now.saturating_duration_since(then);
        let swiping = self.last.is_some_and(|last| since(last) < Self::PAUSE);
        if delta % Wheel::NOTCH == 0 && !swiping {
            *self = Self::default();
            return -(delta / Wheel::NOTCH);
        }
        self.last = Some(now);
        if delta.signum() != self.direction {
            self.direction = delta.signum();
            self.part = 0;
            self.moved = None;
        }
        if let Some((at, least)) = self.moved
            && swiping
        {
            // What coasts only gets slower: a clear rise is the next swipe. The
            // fingers may still be gaining speed right after the month moved.
            let next = since(at) >= Self::PAUSE && delta.abs() >= least * 3 + 12;
            if !next {
                self.moved = Some((at, least.min(delta.abs())));
                return 0;
            }
        }
        self.moved = None;
        self.part += delta;
        if self.part.abs() < Self::SWIPE {
            return 0;
        }
        self.part = 0;
        self.moved = Some((now, delta.abs()));
        -delta.signum()
    }
}

/// Move `months` months, as that many presses of a month button do.
pub fn handle_wheel(state: &mut CalendarState, months: i32) -> PopupOutcome {
    let target = if months < 0 {
        HitTarget::PrevMonth
    } else {
        HitTarget::NextMonth
    };
    let mut outcome = PopupOutcome::Ignored;
    // A message holds a signed 16-bit delta, so this is at most 273 steps.
    for _ in 0..months.unsigned_abs() {
        if handle_click(state, target) != PopupOutcome::Repaint {
            break;
        }
        outcome = PopupOutcome::Repaint;
    }
    outcome
}

/// Format `"Month YYYY"` with the clock's month names.
pub fn header_title(names: &DateNames, month: YearMonth) -> String {
    format!("{} {}", names.month(month.month(), false), month.year())
}

/// What a title over the grid can say: in full, and short for where that does
/// not fit.
pub fn title_labels(names: &DateNames, month: YearMonth) -> [String; 2] {
    let short = names.month_short(month.month(), false);
    [
        header_title(names, month),
        format!("{short} {}", month.year()),
    ]
}

/// How the last copy of the selected day went.
pub type CopyResult = Result<(), ClipboardError>;

/// The selected day in the user's clock format, and how copying it went.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DayLine {
    date: Date,
    /// All its lines, joined by `\n`: what Copy takes and a screen reader reads.
    text: Arc<str>,
    /// The names of the clock's format, for the rest of the calendar.
    names: Names,
    copied: Option<CopyResult>,
    /// How often a copy was tried, so that each one is announced.
    attempts: u32,
}
impl DayLine {
    pub fn new(format: &CompiledFormat, date: Date) -> Self {
        Self {
            date,
            text: format.render_day(date).lines.join("\n").into(),
            names: format.names().clone(),
            copied: None,
            attempts: 0,
        }
    }

    /// Show another day. What was said about a copy goes with the old one.
    pub fn follow(&mut self, format: &CompiledFormat, date: Date) {
        if date != self.date {
            *self = Self {
                attempts: self.attempts,
                ..Self::new(format, date)
            };
        }
    }

    /// The clock format or its names changed.
    pub fn reformat(&mut self, format: &CompiledFormat) {
        let Self { text, names, .. } = Self::new(format, self.date);
        self.names = names;
        if text != self.text {
            self.text = text;
            self.copied = None;
        }
    }

    /// Put the whole text on the clipboard, with Windows line ends.
    pub fn copy(&mut self, clipboard: &mut impl Clipboard) {
        self.copied = Some(clipboard.set_text(&self.text.replace('\n', "\r\n")));
        self.attempts = self.attempts.wrapping_add(1);
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn names(&self) -> &Names {
        &self.names
    }

    pub const fn copied(&self) -> Option<CopyResult> {
        self.copied
    }

    /// Whether the last copy did not work.
    pub const fn failed(&self) -> bool {
        matches!(self.copied, Some(Err(_)))
    }

    pub const fn attempts(&self) -> u32 {
        self.attempts
    }

    /// The result of the last copy in words, on at most two lines; empty before one.
    pub fn status(&self) -> &'static str {
        match self.copied {
            None => "",
            Some(Ok(())) => "Copied to the clipboard.",
            Some(Err(ClipboardError {
                fault: ClipboardFault::Busy,
                ..
            })) => "The clipboard is in use.\nNothing was copied.",
            Some(Err(ClipboardError { replaced: true, .. })) => {
                "Copying failed.\nThe clipboard was cleared."
            }
            Some(Err(_)) => "Copying failed.\nThe clipboard is unchanged.",
        }
    }

    pub fn button_label(&self) -> &'static str {
        match self.copied {
            Some(Ok(())) => "Copied",
            _ => "Copy",
        }
    }

    /// What the box beside the button shows: why a copy failed, or the first two
    /// lines of the text, with an ellipsis when there are more. A line too wide
    /// for the box is cut with an ellipsis when drawn. Copy takes all of it.
    pub fn shown(&self) -> Cow<'_, str> {
        if let Some(Err(_)) = self.copied {
            return self.status().into();
        }
        match self.text.match_indices('\n').nth(DAY_LINES_SHOWN - 1) {
            Some((end, _)) => format!("{} \u{2026}", &self.text[..end]).into(),
            None => Cow::Borrowed(&*self.text),
        }
    }
}

/// The controls that can have the keyboard, in Tab order (reading order).
///
/// The grid is one stop. Its focused day is always the selected day, so moving
/// between controls never changes the date.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum Focus {
    PreviousMonth,
    NextMonth,
    /// Where the pop-up starts.
    #[default]
    Grid,
    Today,
    Copy,
}
impl Focus {
    pub const ORDER: [Self; 5] = [
        Self::PreviousMonth,
        Self::NextMonth,
        Self::Grid,
        Self::Today,
        Self::Copy,
    ];

    /// The control Tab (or, `backwards`, Shift+Tab) moves to; it wraps around
    /// and passes over hidden ones.
    pub fn step(self, backwards: bool, options: CalendarOptions) -> Self {
        let count = Self::ORDER.len();
        let at = Self::ORDER.iter().position(|f| *f == self).unwrap_or(0);
        let by = if backwards { count - 1 } else { 1 };
        (1..=count)
            .map(|steps| Self::ORDER[(at + steps * by) % count])
            .find(|focus| focus.is_shown(options))
            .unwrap_or_default()
    }

    /// This control, or the grid if `options` hides it.
    pub fn within(self, options: CalendarOptions) -> Self {
        if self.is_shown(options) {
            self
        } else {
            Self::Grid
        }
    }

    pub fn is_shown(self, options: CalendarOptions) -> bool {
        self.button().is_none_or(|target| target.is_shown(options))
    }

    /// What Enter or Space presses; nothing on the grid.
    pub const fn button(self) -> Option<HitTarget> {
        match self {
            Self::PreviousMonth => Some(HitTarget::PrevMonth),
            Self::NextMonth => Some(HitTarget::NextMonth),
            Self::Today => Some(HitTarget::Today),
            Self::Copy => Some(HitTarget::Copy),
            Self::Grid => None,
        }
    }

    /// The control a mouse press on `target` gives the keyboard to.
    pub const fn of(target: HitTarget) -> Self {
        match target {
            HitTarget::PrevMonth => Self::PreviousMonth,
            HitTarget::NextMonth => Self::NextMonth,
            HitTarget::Today => Self::Today,
            HitTarget::Copy => Self::Copy,
            HitTarget::Day { .. } => Self::Grid,
        }
    }
}

/// Keys handled by the calendar pop-up.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Key {
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    Escape,
    /// The T key.
    Today,
    /// Ctrl+C.
    Copy,
    Tab,
    /// Shift+Tab.
    BackTab,
    Enter,
    Space,
}

/// Result of handling one keyboard or mouse action.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PopupOutcome {
    Ignored,
    Repaint,
    /// Copy the selected day; only the window can.
    Copy,
    Close,
}

/// Apply a key press.
///
/// As in the ARIA date-grid pattern, the keys that move through dates (arrows,
/// Home, End, Page Up and Page Down) act only while the grid has the keyboard.
/// Enter and Space press the focused button, or select the day the keyboard is on
/// after browsing to another month. Escape, T and Ctrl+C act
/// everywhere: they belong to the window, not to a control. T and Ctrl+C work
/// even when `options` hides the Today button or the selected day.
pub fn handle_key(
    state: &mut CalendarState,
    focus: &mut Focus,
    key: Key,
    shift_or_ctrl: bool,
    options: CalendarOptions,
) -> PopupOutcome {
    let action = match key {
        Key::Escape => return PopupOutcome::Close,
        Key::Copy => return PopupOutcome::Copy,
        Key::Tab | Key::BackTab => {
            *focus = focus.step(key == Key::BackTab, options);
            return PopupOutcome::Repaint;
        }
        Key::Enter | Key::Space => {
            return match focus.button() {
                Some(target) => handle_click(state, target),
                None if state.select(state.cursor()) => PopupOutcome::Repaint,
                None => PopupOutcome::Ignored,
            };
        }
        Key::Today => CalendarMove::Today,
        _ if *focus != Focus::Grid => return PopupOutcome::Ignored,
        Key::Left => CalendarMove::PrevDay,
        Key::Right => CalendarMove::NextDay,
        Key::Up => CalendarMove::PrevWeek,
        Key::Down => CalendarMove::NextWeek,
        Key::Home => CalendarMove::StartOfWeek,
        Key::End => CalendarMove::EndOfWeek,
        Key::PageUp if shift_or_ctrl => CalendarMove::PrevYear,
        Key::PageUp => CalendarMove::PrevMonth,
        Key::PageDown if shift_or_ctrl => CalendarMove::NextYear,
        Key::PageDown => CalendarMove::NextMonth,
    };
    if state.apply(action) {
        PopupOutcome::Repaint
    } else {
        PopupOutcome::Ignored
    }
}

/// Map a completed click on `target` onto `CalendarState`.
pub fn handle_click(state: &mut CalendarState, target: HitTarget) -> PopupOutcome {
    let changed = match target {
        HitTarget::PrevMonth => state.browse(-1),
        HitTarget::NextMonth => state.browse(1),
        HitTarget::Today => state.apply(CalendarMove::Today),
        HitTarget::Copy => return PopupOutcome::Copy,
        HitTarget::Day { month, row, col } => state
            .grid_at(month)
            .and_then(|grid| grid.weeks().get(row).and_then(|w| w.days.get(col)).copied())
            .filter(|day| day.in_range && state.shows(day))
            .is_some_and(|day| state.select(day.date)),
    };
    if changed {
        PopupOutcome::Repaint
    } else {
        PopupOutcome::Ignored
    }
}

fn clamp_axis(start: i64, len: i64, lo: i64, hi: i64) -> i32 {
    let max_start = (hi - len).max(lo);
    start.clamp(lo, max_start) as i32
}

fn align_horizontal(anchor: PhysicalRect, work_area: PhysicalRect, width: i32) -> i32 {
    let anchor_center = i64::from(anchor.left()) + i64::from(anchor.right());
    let work_center = i64::from(work_area.left()) + i64::from(work_area.right());
    let preferred = if anchor_center >= work_center {
        i64::from(anchor.right()) - i64::from(width)
    } else {
        i64::from(anchor.left())
    };
    clamp_axis(
        preferred,
        i64::from(width),
        i64::from(work_area.left()),
        i64::from(work_area.right()),
    )
}

fn align_vertical(anchor: PhysicalRect, work_area: PhysicalRect, height: i32) -> i32 {
    let anchor_center = i64::from(anchor.top()) + i64::from(anchor.bottom());
    let work_center = i64::from(work_area.top()) + i64::from(work_area.bottom());
    let preferred = if anchor_center >= work_center {
        i64::from(anchor.bottom()) - i64::from(height)
    } else {
        i64::from(anchor.top())
    };
    clamp_axis(
        preferred,
        i64::from(height),
        i64::from(work_area.top()),
        i64::from(work_area.bottom()),
    )
}

/// Place a pop-up of `popup_size` beside `anchor` while keeping it entirely
/// inside `work_area`.
///
/// Covers taskbars docked on any screen edge (bottom, top, left, right), clocks
/// moved off the taskbar (top/bottom of the screen), auto-hide taskbars, second
/// clocks at the far end of a taskbar, negative monitor coordinates and mixed DPI.
pub fn place_popup(
    anchor: PhysicalRect,
    work_area: PhysicalRect,
    popup_size: PixelSize,
    gap_px: i32,
) -> PhysicalRect {
    let width = popup_size.width.min(work_area.width()).max(1);
    let height = popup_size.height.min(work_area.height()).max(1);
    let gap = i64::from(gap_px.max(0));
    let w = i64::from(width);
    let h = i64::from(height);
    let wl = i64::from(work_area.left());
    let wr = i64::from(work_area.right());
    let wt = i64::from(work_area.top());
    let wb = i64::from(work_area.bottom());

    let (left, top) = if anchor.top() >= work_area.bottom() {
        // Bottom taskbar: sit above the clock.
        (
            align_horizontal(anchor, work_area, width),
            clamp_axis(i64::from(anchor.top()) - gap - h, h, wt, wb),
        )
    } else if anchor.bottom() <= work_area.top() {
        // Top taskbar: sit below the clock.
        (
            align_horizontal(anchor, work_area, width),
            clamp_axis(i64::from(anchor.bottom()) + gap, h, wt, wb),
        )
    } else if anchor.right() <= work_area.left() {
        // Left taskbar: sit to the right of the clock.
        (
            clamp_axis(i64::from(anchor.right()) + gap, w, wl, wr),
            align_vertical(anchor, work_area, height),
        )
    } else if anchor.left() >= work_area.right() {
        // Right taskbar: sit to the left of the clock.
        (
            clamp_axis(i64::from(anchor.left()) - gap - w, w, wl, wr),
            align_vertical(anchor, work_area, height),
        )
    } else {
        // Anchor lies inside the work area (off-taskbar clock, auto-hide bar, or
        // explicit anchor). Prefer above for lower-half anchors and below for
        // upper-half anchors, falling back to the opposite vertical or horizontal
        // side when room is tight.
        let space_above = i64::from(anchor.top()) - wt;
        let space_below = wb - i64::from(anchor.bottom());
        let space_left = i64::from(anchor.left()) - wl;
        let space_right = wr - i64::from(anchor.right());
        let needed_v = h + gap;
        let needed_h = w + gap;
        let lower_half = i64::from(anchor.top()) + i64::from(anchor.bottom()) >= wt + wb;

        if lower_half && space_above >= needed_v {
            (
                align_horizontal(anchor, work_area, width),
                clamp_axis(i64::from(anchor.top()) - gap - h, h, wt, wb),
            )
        } else if !lower_half && space_below >= needed_v {
            (
                align_horizontal(anchor, work_area, width),
                clamp_axis(i64::from(anchor.bottom()) + gap, h, wt, wb),
            )
        } else if space_above >= needed_v {
            (
                align_horizontal(anchor, work_area, width),
                clamp_axis(i64::from(anchor.top()) - gap - h, h, wt, wb),
            )
        } else if space_below >= needed_v {
            (
                align_horizontal(anchor, work_area, width),
                clamp_axis(i64::from(anchor.bottom()) + gap, h, wt, wb),
            )
        } else if space_left >= needed_h || space_right >= needed_h {
            let x = if space_left >= space_right {
                clamp_axis(i64::from(anchor.left()) - gap - w, w, wl, wr)
            } else {
                clamp_axis(i64::from(anchor.right()) + gap, w, wl, wr)
            };
            (x, align_vertical(anchor, work_area, height))
        } else {
            let y = if space_above >= space_below {
                clamp_axis(i64::from(anchor.top()) - gap - h, h, wt, wb)
            } else {
                clamp_axis(i64::from(anchor.bottom()) + gap, h, wt, wb)
            };
            (align_horizontal(anchor, work_area, width), y)
        }
    };

    PhysicalRect::new(left, top, width, height)
        .expect("clamped width and height inside work_area form a valid rect")
}

#[cfg(windows)]
mod native;
#[cfg(windows)]
pub(crate) use native::CalendarPictureSurface;
#[cfg(windows)]
mod provider;
#[cfg(windows)]
pub use native::{CalendarPopup, default_anchor, monitor_work_area};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::font_size_px;
    use crate::theme::contrast_ratio;
    use clock_core::calendar::max_date;
    use time::Month;

    fn rect(left: i32, top: i32, width: i32, height: i32) -> PhysicalRect {
        PhysicalRect::new(left, top, width, height).unwrap()
    }

    fn intersects(a: PhysicalRect, b: PhysicalRect) -> bool {
        a.left() < b.right() && b.left() < a.right() && a.top() < b.bottom() && b.top() < a.bottom()
    }

    fn d(year: i32, month: u8, day: u8) -> Date {
        Date::from_calendar_date(year, Month::try_from(month).unwrap(), day).unwrap()
    }

    #[test]
    fn light_and_dark_color_sets_meet_contrast_requirements() {
        for (name, c) in [
            ("light", CalendarColors::LIGHT),
            ("dark", CalendarColors::DARK),
        ] {
            assert!(
                contrast_ratio(c.background, c.text) >= 7.0,
                "{name} text contrast"
            );
            assert!(
                contrast_ratio(c.background, c.muted_text) >= 4.5,
                "{name} muted_text contrast"
            );
            assert!(
                contrast_ratio(c.background, c.week_numbers) >= 4.5,
                "{name} week_numbers contrast"
            );
            assert!(
                contrast_ratio(c.background, c.today) >= 4.5,
                "{name} today contrast"
            );
            assert!(
                contrast_ratio(c.selected, c.selected_text) >= 4.5,
                "{name} selected_text contrast"
            );
        }
    }

    #[test]
    fn following_windows_takes_the_windows_mode_and_high_contrast_first() {
        use SystemAppearance::{Accent, Dark, HighContrast, Light};
        let pick = CalendarColors::for_windows;
        assert_eq!(pick(Light), CalendarColors::LIGHT);
        assert_eq!(pick(Dark), CalendarColors::DARK);
        // A light accent is still the dark mode of Windows.
        assert_eq!(
            pick(Accent {
                background: Rgb::new(250, 220, 90)
            }),
            CalendarColors::DARK
        );

        let background = Rgb::new(0, 0, 0);
        let foreground = Rgb::new(255, 255, 0);
        let c = pick(HighContrast {
            background,
            foreground,
        });
        assert_eq!(
            (c.background, c.text, c.selected, c.selected_text),
            (background, foreground, foreground, background)
        );
        for color in [c.muted_text, c.week_numbers, c.today, c.border] {
            assert_eq!(color, foreground);
        }
    }

    /// An estimate that runs on any host; `native` measures the real text with
    /// DirectWrite on Windows.
    #[test]
    fn labels_have_room_inside_the_window_at_every_scale_and_combination() {
        for (dpi, options) in every_layout() {
            let layout = CalendarLayout::new(dpi, options);
            let fonts = calendar_fonts(options.spacing);
            let mut labels = vec![
                (layout.header_title, fonts.header, "September 9998"),
                (layout.prev_button, fonts.button, "<"),
                (layout.next_button, fonts.button, ">"),
                (layout.day_cells[5][6], fonts.day, "31"),
            ];
            labels.extend(layout.week_header.map(|rect| (rect, fonts.caption, "Wk")));
            labels.extend(
                layout
                    .week_cells
                    .map(|cells| (cells[5], fonts.caption, "53")),
            );
            labels.extend(
                layout
                    .today_button
                    .map(|rect| (rect, fonts.button, "Today")),
            );
            labels.extend(
                layout
                    .copy_button
                    .map(|rect| (rect, fonts.button, "Copied")),
            );
            labels.extend(
                layout
                    .weekday_headers
                    .map(|rect| (rect, fonts.caption, "Mo")),
            );
            // The longest message about a failed copy. It is a sentence of mostly
            // narrow letters: 0.46 em a character in Selawik, which has Segoe UI's
            // widths. The narrower window is bounded by 0.48 em, not by 0.62.
            let message = (
                layout.status_rect(0),
                fonts.day,
                "The clipboard is unchanged.",
            );
            let message_em = if options.hide_week_numbers {
                0.48
            } else {
                0.62
            };
            let labels = labels
                .into_iter()
                .map(|label| (label, 0.62))
                .chain([(message, message_em)]);
            for ((rect, points, text), em) in labels {
                let font = font_size_px(points, dpi).unwrap();
                // Generous bounds for Segoe UI: the width above, 1.34 em a line.
                assert!(
                    rect.width() as f32 >= text.len() as f32 * font * em,
                    "dpi={dpi} {text} width"
                );
                assert!(
                    rect.height() as f32 >= font * 1.34,
                    "dpi={dpi} {text} height"
                );
                assert!(rect.left >= 0 && rect.top >= 0, "dpi={dpi} {text}");
                assert!(rect.right <= layout.size.width, "dpi={dpi} {text}");
                assert!(rect.bottom <= layout.size.height, "dpi={dpi} {text}");
            }
        }
    }

    /// A state of `today` as `layout` shows it.
    fn state_of(layout: &CalendarLayout, today: Date) -> CalendarState {
        let mut state = CalendarState::new(today);
        state.set_view(layout.options.view);
        state
    }

    /// Every spacing and choice of parts, in every view.
    fn every_options() -> Vec<CalendarOptions> {
        CalendarSpacing::ALL
            .into_iter()
            .flat_map(|spacing| {
                (0..32u8).map(move |bits| CalendarOptions {
                    spacing,
                    hide_today: bits & 1 != 0,
                    hide_selected_day: bits & 2 != 0,
                    hide_week_numbers: bits & 4 != 0,
                    view: CalendarView::ALL[usize::from(bits / 8)],
                })
            })
            .collect()
    }

    /// The same at 100%, 125%, 150% and 200%.
    fn every_layout() -> Vec<(u32, CalendarOptions)> {
        [96, 120, 144, 192]
            .into_iter()
            .flat_map(|dpi| every_options().into_iter().map(move |o| (dpi, o)))
            .collect()
    }

    #[test]
    fn the_default_layout_keeps_its_size_and_click_points() {
        // What scripts/test-rust-calendar.ps1 clicks, at 100%.
        let layout = CalendarLayout::for_dpi(96);
        assert_eq!((layout.size.width, layout.size.height), (302, 344));
        assert_eq!(layout.today_button, Some(ClientRect::new(214, 268, 76, 28)));
        assert_eq!(layout.copy_button, Some(ClientRect::new(226, 302, 64, 28)));
        assert_eq!(layout.week_header, Some(ClientRect::new(12, 52, 32, 24)));
        assert_eq!(layout.week_divider, Some(ClientRect::new(48, 52, 1, 208)));
        assert_eq!(layout.day_cells[0][0], ClientRect::new(52, 80, 34, 30));
        let size = |spacing, hide_today, hide_selected_day| {
            let size = CalendarLayout::new(
                96,
                CalendarOptions {
                    spacing,
                    hide_today,
                    hide_selected_day,
                    hide_week_numbers: false,
                    view: CalendarView::Month,
                },
            )
            .size;
            (size.width, size.height)
        };
        use CalendarSpacing::{Comfortable, Compact, Large};
        assert_eq!(size(Comfortable, true, false), (302, 312));
        assert_eq!(size(Comfortable, false, true), (302, 308));
        assert_eq!(size(Comfortable, true, true), (302, 272));
        assert_eq!(size(Compact, false, false), (280, 298));
        assert_eq!(size(Compact, true, false), (280, 270));
        assert_eq!(size(Compact, false, true), (280, 262));
        assert_eq!(size(Compact, true, true), (280, 230));
        assert_eq!(size(Large, false, false), (392, 454));
        assert_eq!(size(Large, true, false), (392, 412));
        assert_eq!(size(Large, false, true), (392, 404));
        assert_eq!(size(Large, true, true), (392, 358));

        // Without week numbers, narrower and as high.
        for (spacing, width, height) in [
            (Comfortable, 262, 344),
            (Compact, 240, 298),
            (Large, 340, 454),
        ] {
            let options = CalendarOptions {
                spacing,
                hide_week_numbers: true,
                ..Default::default()
            };
            let size = CalendarLayout::new(96, options).size;
            assert_eq!((size.width, size.height), (width, height), "{spacing:?}");
        }
        // What scripts/test-rust-calendar.ps1 clicks without them.
        let layout = CalendarLayout::new(
            96,
            CalendarOptions {
                hide_week_numbers: true,
                ..Default::default()
            },
        );
        assert_eq!(layout.today_button, Some(ClientRect::new(174, 268, 76, 28)));
        assert_eq!(layout.day_cells[1][2], ClientRect::new(80, 110, 34, 30));
    }

    #[test]
    fn hiding_the_week_numbers_takes_out_their_column_and_nothing_else() {
        for (dpi, options) in every_layout() {
            if options.hide_week_numbers {
                continue;
            }
            let shown = CalendarLayout::new(dpi, options);
            let hidden = CalendarLayout::new(
                dpi,
                CalendarOptions {
                    hide_week_numbers: true,
                    ..options
                },
            );
            assert!(shown.week_header.is_some() && shown.week_cells.is_some());
            assert!(shown.week_divider.is_some());
            assert_eq!(
                (hidden.week_header, hidden.week_cells, hidden.week_divider),
                (None, None, None)
            );
            // The days take the column's place, at the left margin or beside
            // the strip, and everything to the right of it moves left by its
            // width.
            let start = shown.week_header.unwrap().left;
            assert_eq!(hidden.day_cells[0][0].left, start);
            assert_eq!(hidden.strip, shown.strip);
            let column = shown.day_cells[0][0].left - start;
            let moved =
                |r: ClientRect| ClientRect::new(r.left - column, r.top, r.width(), r.height());
            // Each month loses one; what ends at the right edge moves by all.
            let months = if options.view == CalendarView::SideBySide {
                3
            } else {
                1
            };
            let all = column * months;
            let moved_all =
                |r: ClientRect| ClientRect::new(r.left - all, r.top, r.width(), r.height());
            assert_eq!(hidden.size.width, shown.size.width - all);
            assert_eq!(hidden.size.height, shown.size.height);
            assert_eq!(hidden.day_cells, shown.day_cells.map(|row| row.map(moved)));
            assert_eq!(hidden.weekday_headers, shown.weekday_headers.map(moved));
            assert_eq!(hidden.prev_button, moved_all(shown.prev_button));
            assert_eq!(hidden.next_button, moved_all(shown.next_button));
            assert_eq!(hidden.today_button, shown.today_button.map(moved_all));
            assert_eq!(hidden.copy_button, shown.copy_button.map(moved_all));
            // The title and the selected day keep their left edge and lose width.
            let narrower = |r: ClientRect| ClientRect {
                right: r.right - column,
                ..r
            };
            assert_eq!(hidden.header_title, narrower(shown.header_title));
            assert_eq!(
                hidden.day_text,
                shown.day_text.map(|r| ClientRect {
                    right: r.right - all,
                    ..r
                })
            );
            assert_eq!(hidden.footer_divider_y, shown.footer_divider_y);
        }
    }

    #[test]
    fn three_months_stand_side_by_side_under_one_header_row_and_footer() {
        for (dpi, options) in every_layout() {
            if options.view != CalendarView::Month {
                continue;
            }
            let one = CalendarLayout::new(dpi, options);
            let three = CalendarLayout::new(
                dpi,
                CalendarOptions {
                    view: CalendarView::SideBySide,
                    ..options
                },
            );
            let pitch = three.month_pitch;
            // Two margins between a month and the next.
            assert_eq!(pitch, one.size.width, "{dpi} {options:?}");
            assert_eq!(three.size.width, one.size.width + 2 * pitch);
            assert_eq!(three.size.height, one.size.height);
            // The first month is where the only one is.
            assert_eq!(three.header_title, one.header_title);
            assert_eq!(three.day_cells, one.day_cells);
            assert_eq!(three.weekday_headers, one.weekday_headers);
            assert_eq!(three.week_cells, one.week_cells);
            assert_eq!(three.week_divider, one.week_divider);
            // The buttons move to the last month.
            let last = |r: ClientRect| three.in_month(2, r);
            assert_eq!(three.prev_button, last(one.prev_button));
            assert_eq!(three.next_button, last(one.next_button));
            assert_eq!(three.today_button, one.today_button.map(last));
            assert_eq!(three.copy_button, one.copy_button.map(last));
            // The selected day has the width the months give it.
            assert_eq!(
                three.day_text,
                one.day_text.map(|r| ClientRect {
                    right: r.right + 2 * pitch,
                    ..r
                })
            );
            // No month overlaps another.
            let grid_right = three.day_cells[0][DAYS_PER_WEEK - 1].right;
            let next_left = three
                .in_month(1, three.week_header.unwrap_or(three.weekday_headers[0]))
                .left;
            assert!(grid_right < next_left);
        }
        // The sizes at 100%, as the website and the desktop checks have them.
        use CalendarSpacing::{Comfortable, Compact, Large};
        for (spacing, hide_week_numbers, width, height) in [
            (Compact, false, 840, 298),
            (Comfortable, false, 906, 344),
            (Large, false, 1176, 454),
            (Compact, true, 720, 298),
            (Comfortable, true, 786, 344),
            (Large, true, 1020, 454),
        ] {
            let options = CalendarOptions {
                spacing,
                hide_week_numbers,
                view: CalendarView::SideBySide,
                ..Default::default()
            };
            let size = CalendarLayout::new(96, options).size;
            assert_eq!((size.width, size.height), (width, height), "{spacing:?}");
        }
        // What scripts/test-rust-calendar.ps1 clicks.
        let options = CalendarOptions {
            view: CalendarView::SideBySide,
            ..Default::default()
        };
        let layout = CalendarLayout::new(96, options);
        let day = layout.in_month(0, layout.day_cells[1][0]);
        assert_eq!(day, ClientRect::new(52, 110, 34, 30));
        assert_eq!(layout.next_button, ClientRect::new(866, 14, 28, 28));
        assert_eq!(layout.today_button, Some(ClientRect::new(818, 268, 76, 28)));
    }

    #[test]
    fn blank_cells_beside_a_month_cannot_be_pointed_at_or_clicked() {
        let options = CalendarOptions {
            view: CalendarView::SideBySide,
            ..Default::default()
        };
        let layout = CalendarLayout::new(96, options);
        let state = state_of(&layout, d(2026, 12, 27));
        let mut dates = Vec::new();
        for month in 0..3 {
            for row in 0..GRID_WEEKS {
                for col in 0..DAYS_PER_WEEK {
                    let cell = layout.in_month(month, layout.day_cells[row][col]);
                    let (x, y) = (cell.left + 1, cell.top + 1);
                    let target = HitTarget::Day { month, row, col };
                    assert_eq!(layout.hit_test(&state, x, y), Some(target));
                    let mut after = state;
                    let outcome = handle_click(&mut after, target);
                    if layout.target_at(&state, x, y).is_some() {
                        dates.push(after.selected());
                        // A click on a visible day never moves the months.
                        assert_eq!(after.first_shown(), state.first_shown());
                    } else {
                        assert_eq!((outcome, after), (PopupOutcome::Ignored, state));
                    }
                }
            }
        }
        // November, December and January, each date once, in order.
        assert_eq!(dates.len(), 30 + 31 + 31);
        assert_eq!(dates.first(), Some(&d(2026, 11, 1)));
        assert_eq!(dates.last(), Some(&d(2027, 1, 31)));
        assert!(dates.windows(2).all(|p| p[0].next_day() == Some(p[1])));
    }

    #[test]
    fn three_months_become_one_before_the_spacing_becomes_smaller() {
        use CalendarSpacing::{Comfortable, Compact, Large};
        // A display's size and scaling, the chosen spacing, and what is shown,
        // with the clock on a bottom taskbar 48 pixels high at 100%.
        for (width, height, dpi, chosen, spacing, months) in [
            (1920, 1080, 96, Large, Large, 3),
            (1920, 1080, 192, Comfortable, Comfortable, 3),
            // Three comfortable months would fit, but the spacing stays.
            (1920, 1080, 192, Large, Large, 1),
            (1024, 768, 96, Comfortable, Comfortable, 3),
            (1024, 768, 96, Large, Large, 1),
            // Portrait.
            (1080, 1920, 96, Large, Large, 1),
            (800, 1280, 96, Compact, Compact, 1),
            (1366, 768, 192, Large, Compact, 1),
            // Too low for three comfortable months, and for one.
            (1920, 600, 192, Comfortable, Compact, 1),
        ] {
            let bar = scale_dip(48, dpi);
            let work = rect(0, 0, width, height - bar);
            let clock = rect(width - 2 * bar, height - bar, 2 * bar, bar);
            let options = CalendarOptions {
                spacing: chosen,
                view: CalendarView::SideBySide,
                ..Default::default()
            };
            let layout = CalendarLayout::fitting(dpi, options, clock, work);
            let shown = match layout.options.view {
                CalendarView::SideBySide => 3,
                _ => 1,
            };
            assert_eq!(
                (layout.options.spacing, shown),
                (spacing, months),
                "{width}x{height} at {dpi}, {chosen:?}"
            );
            let popup = place_popup(clock, work, layout.size, scale_dip(POPUP_GAP_DIP, dpi));
            assert!(work.contains(popup));
        }
        // Beside a side taskbar, to the pixel: 906 and the gap of 8.
        let options = CalendarOptions {
            view: CalendarView::SideBySide,
            ..Default::default()
        };
        let side = rect(0, 500, 64, 48);
        let view = |width| {
            CalendarLayout::fitting(96, options, side, rect(64, 0, width, 600))
                .options
                .view
        };
        assert_eq!(
            (view(914), view(913)),
            (CalendarView::SideBySide, CalendarView::Month)
        );
    }

    #[test]
    fn large_has_what_the_desktop_checks_click_and_bigger_targets_and_text() {
        use CalendarSpacing::{Comfortable, Large};
        // What scripts/test-rust-calendar.ps1 clicks, at 100%.
        let layout = CalendarLayout::new(
            96,
            CalendarOptions {
                spacing: Large,
                ..Default::default()
            },
        );
        assert_eq!(layout.today_button, Some(ClientRect::new(280, 352, 96, 36)));
        assert_eq!(layout.copy_button, Some(ClientRect::new(296, 398, 80, 36)));
        assert_eq!(layout.prev_button, ClientRect::new(298, 20, 36, 36));
        assert_eq!(layout.next_button, ClientRect::new(340, 20, 36, 36));
        assert_eq!(layout.header_title, ClientRect::new(16, 16, 276, 44));
        assert_eq!(layout.week_header, Some(ClientRect::new(16, 68, 42, 30)));
        assert_eq!(layout.day_cells[1][2], ClientRect::new(156, 142, 44, 40));
        for cell in layout.day_cells.iter().flatten() {
            assert!(cell.width() >= 40 && cell.height() >= 40);
        }
        for button in [
            layout.prev_button,
            layout.next_button,
            layout.today_button.unwrap(),
            layout.copy_button.unwrap(),
        ] {
            assert!(button.height() >= 32 && button.width() >= 32);
        }
        let (usual, large) = (calendar_fonts(Comfortable), calendar_fonts(Large));
        for (small, big) in [
            (usual.header, large.header),
            (usual.button, large.button),
            (usual.day, large.day),
            (usual.caption, large.caption),
        ] {
            assert!(
                u32::from(big) * 4 >= u32::from(small) * 5,
                "{small} to {big}"
            );
        }
    }

    #[test]
    fn the_largest_spacing_up_to_the_chosen_one_that_fits_beside_the_clock_is_used() {
        use CalendarSpacing::{Comfortable, Compact, Large};
        // A display's size, its scaling, and what Large becomes there, with the
        // clock on a bottom taskbar 48 pixels high at 100%.
        for (width, height, dpi, expected) in [
            (1024, 768, 96, Large),
            (1366, 768, 96, Large),
            (1366, 768, 144, Large),
            (1920, 1080, 192, Large),
            (1920, 1080, 240, Comfortable),
            (1366, 768, 168, Comfortable),
            (1366, 768, 192, Compact),
            (1280, 720, 192, Compact),
            // Nothing fits: compact all the same.
            (1024, 600, 192, Compact),
        ] {
            let bar = scale_dip(48, dpi);
            let work = rect(0, 0, width, height - bar);
            let clock = rect(width - 2 * bar, height - bar, 2 * bar, bar);
            for chosen in CalendarSpacing::ALL {
                let options = CalendarOptions {
                    spacing: chosen,
                    ..Default::default()
                };
                let layout = CalendarLayout::fitting(dpi, options, clock, work);
                let order = |s| CalendarSpacing::ALL.iter().position(|&o| o == s);
                let wanted = if order(chosen) < order(expected) {
                    chosen
                } else {
                    expected
                };
                assert_eq!(
                    layout.options.spacing, wanted,
                    "{width}x{height} at {dpi}, {chosen:?}"
                );
                assert_eq!(layout, CalendarLayout::new(dpi, layout.options));
                let gap = scale_dip(POPUP_GAP_DIP, dpi);
                let popup = place_popup(clock, work, layout.size, gap);
                assert!(work.contains(popup));
            }
        }
    }

    #[test]
    fn the_clock_and_the_gap_beside_it_count_towards_fitting() {
        use CalendarSpacing::{Comfortable, Compact, Large};
        let large = CalendarOptions {
            spacing: Large,
            ..Default::default()
        };
        let fitted = |options, clock, work| {
            CalendarLayout::fitting(96, options, clock, work)
                .options
                .spacing
        };
        // Above a bottom taskbar: 454 and the gap of 8 are needed, not 454 alone.
        let clock = |top| rect(900, top, 100, 48);
        assert_eq!(fitted(large, clock(462), rect(0, 0, 1000, 462)), Large);
        assert_eq!(
            fitted(large, clock(461), rect(0, 0, 1000, 461)),
            Comfortable
        );
        // Beside a side taskbar it is the width that counts.
        let side = rect(0, 500, 64, 48);
        assert_eq!(fitted(large, side, rect(64, 0, 400, 600)), Large);
        assert_eq!(fitted(large, side, rect(64, 0, 399, 600)), Comfortable);
        // A clock as wide as the screen, off the taskbar: only room above or
        // below it counts, and a pop-up must not cover it.
        let work = rect(0, 0, 1024, 720);
        let across = rect(0, 400, 1024, 320);
        assert_eq!(fitted(large, across, work), Comfortable);
        assert_eq!(fitted(large, rect(0, 310, 1024, 410), work), Compact);
        // A side with room keeps Large for a clock in the middle of the screen.
        assert_eq!(fitted(large, rect(500, 360, 100, 48), work), Large);
        // Hidden parts make it shorter, and so it fits where the whole did not.
        let short = CalendarOptions {
            spacing: Large,
            hide_today: true,
            hide_selected_day: true,
            ..Default::default()
        };
        let work = rect(0, 0, 1000, 370);
        assert_eq!(fitted(short, clock(370), work), Large);
        assert_eq!(fitted(large, clock(370), work), Comfortable);
        // Without week numbers it is narrower, and so fits beside a side
        // taskbar where the whole did not.
        let narrow = CalendarOptions {
            spacing: Large,
            hide_week_numbers: true,
            ..Default::default()
        };
        assert_eq!(fitted(narrow, side, rect(64, 0, 348, 600)), Large);
        assert_eq!(fitted(large, side, rect(64, 0, 348, 600)), Comfortable);
        assert_eq!(fitted(narrow, side, rect(64, 0, 347, 600)), Comfortable);
    }

    #[test]
    fn every_size_stays_beside_the_clock_and_inside_the_work_area() {
        // A bottom, top, left and right taskbar, and a clock off the taskbar.
        let places = [
            (rect(0, 0, 3840, 2064), rect(3692, 2064, 148, 96)),
            (rect(0, 96, 3840, 2064), rect(3692, 0, 148, 96)),
            (rect(128, 0, 3712, 2160), rect(0, 2064, 128, 96)),
            (rect(0, 0, 3712, 2160), rect(3712, 2064, 128, 96)),
            (rect(0, 0, 3840, 2064), rect(1900, 0, 148, 96)),
        ];
        for (dpi, options) in every_layout() {
            let size = CalendarLayout::new(dpi, options).size;
            for (work, clock) in places {
                let popup = place_popup(clock, work, size, scale_dip(POPUP_GAP_DIP, dpi));
                assert!(work.contains(popup), "{dpi} {options:?} {clock:?}");
                assert!(!intersects(popup, clock), "{dpi} {options:?} {clock:?}");
                assert_eq!(
                    (popup.width(), popup.height()),
                    (size.width, size.height),
                    "{dpi} {options:?}"
                );
            }
        }
    }

    #[test]
    fn tab_and_clicks_reach_only_what_is_shown() {
        use Focus::{Copy, Grid, NextMonth, PreviousMonth, Today};
        for options in every_options() {
            let mut order = vec![PreviousMonth, NextMonth, Grid];
            order.extend((!options.hide_today).then_some(Today));
            order.extend((!options.hide_selected_day).then_some(Copy));
            // Around once in each direction, from where the pop-up starts.
            let mut state = CalendarState::new(d(2026, 12, 27));
            let mut focus = Focus::default();
            assert_eq!(focus, Grid);
            for backwards in [false, true] {
                for step in 1..=order.len() {
                    let key = if backwards { Key::BackTab } else { Key::Tab };
                    handle_key(&mut state, &mut focus, key, false, options);
                    let at = if backwards {
                        2 + order.len() - step
                    } else {
                        2 + step
                    };
                    assert_eq!(focus, order[at % order.len()], "{options:?} {key:?}");
                }
            }
            for focus in Focus::ORDER {
                let shown = order.contains(&focus);
                assert_eq!(focus.is_shown(options), shown);
                assert_eq!(focus.within(options), if shown { focus } else { Grid });
            }

            // T and Ctrl+C work whatever is shown.
            state.apply(CalendarMove::NextMonth);
            let mut focus = Grid;
            handle_key(&mut state, &mut focus, Key::Today, false, options);
            assert_eq!(state.selected(), d(2026, 12, 27));
            assert_eq!(
                handle_key(&mut state, &mut focus, Key::Copy, true, options),
                PopupOutcome::Copy
            );
        }
    }

    #[test]
    fn layout_scales_cleanly_across_dpis_and_hit_tests_every_target() {
        let mut layouts = every_layout();
        layouts.extend([0, 240].map(|dpi| (dpi, CalendarOptions::default())));
        for (dpi, options) in layouts {
            let layout = CalendarLayout::new(dpi, options);
            let bounds = ClientRect::new(0, 0, layout.size.width, layout.size.height);

            // Every interactive rect is non-empty and inside the window.
            let mut rects = vec![
                (HitTarget::PrevMonth, layout.prev_button),
                (HitTarget::NextMonth, layout.next_button),
            ];
            rects.extend(layout.today_button.map(|r| (HitTarget::Today, r)));
            rects.extend(layout.copy_button.map(|r| (HitTarget::Copy, r)));
            // Hidden parts have no place, and nothing else does.
            assert_eq!(layout.today_button.is_none(), options.hide_today);
            assert_eq!(layout.copy_button.is_none(), options.hide_selected_day);
            assert_eq!(layout.day_text.is_none(), options.hide_selected_day);
            let state = state_of(&layout, d(2026, 12, 27));
            let mut lowest_cell = 0;
            for month in 0..state.grids() {
                for row in 0..state.grid_rows(month) {
                    for col in 0..DAYS_PER_WEEK {
                        let cell = layout.day_rect(&state, month, row, col);
                        lowest_cell = lowest_cell.max(cell.bottom);
                        rects.push((HitTarget::Day { month, row, col }, cell));
                    }
                }
            }

            for (i, (target, r)) in rects.iter().enumerate() {
                assert!(r.width() > 0 && r.height() > 0, "dpi={dpi} {target:?}");
                assert!(
                    r.left >= bounds.left
                        && r.top >= bounds.top
                        && r.right <= bounds.right
                        && r.bottom <= bounds.bottom,
                    "dpi={dpi} {target:?} out of bounds"
                );
                let cx = (r.left + r.right) / 2;
                let cy = (r.top + r.bottom) / 2;
                assert_eq!(layout.hit_test(&state, cx, cy), Some(*target), "dpi={dpi}");

                // No pair of interactive rects overlaps.
                for (other_target, other) in &rects[i + 1..] {
                    let overlap = r.left < other.right
                        && other.left < r.right
                        && r.top < other.bottom
                        && other.top < r.bottom;
                    assert!(!overlap, "dpi={dpi}: {target:?} overlaps {other_target:?}");
                }
            }

            // Big enough to click: at least 24 by 24 at 100%.
            let smallest = scale_dip(24, layout.dpi);
            for (target, r) in &rects {
                assert!(
                    r.width() >= smallest && r.height() >= smallest,
                    "dpi={dpi} {options:?} {target:?}: {r:?}"
                );
            }

            // Large: days of 40 by 40 and buttons 32 high, at least.
            if options.spacing == CalendarSpacing::Large {
                for (target, r) in &rects {
                    let least = scale_dip(
                        if matches!(target, HitTarget::Day { .. }) {
                            40
                        } else {
                            32
                        },
                        layout.dpi,
                    );
                    assert!(r.height() >= least, "dpi={dpi} {target:?}: {r:?}");
                }
            }

            // The footer is as tall as what is in it: the window ends one margin
            // below the last thing shown, and the divider is there only above it.
            let grid_bottom = lowest_cell;
            let lowest = [layout.today_button, layout.day_text]
                .into_iter()
                .flatten()
                .map(|r| r.bottom)
                .max();
            assert_eq!(
                bounds.bottom - lowest.unwrap_or(grid_bottom),
                layout.header_title.top,
                "dpi={dpi} {options:?}"
            );
            assert_eq!(layout.footer_divider_y.is_some(), lowest.is_some());

            // The selected day is inside the window, clear of the buttons, is
            // not a button itself and has room for two lines.
            if let (Some(text), Some(copy)) = (layout.day_text, layout.copy_button) {
                assert!(text.left >= 0 && text.right <= copy.left);
                assert!(text.top >= layout.today_button.map_or(grid_bottom, |r| r.bottom));
                assert!(text.bottom <= bounds.bottom);
                assert!(copy.right <= bounds.right);
                assert_eq!(layout.hit_test(&state, text.left + 1, text.top + 1), None);
                let font = font_size_px(calendar_fonts(options.spacing).day, layout.dpi).unwrap();
                assert!(text.height() as f32 >= 2.0 * font * 1.33, "dpi={dpi}");
            }
            // A failed copy has two lines in the title too.
            let font = font_size_px(calendar_fonts(options.spacing).day, layout.dpi).unwrap();
            assert!(layout.status_rect(0).height() as f32 >= 2.0 * font * 1.33);

            // Outer padding and week-number column are not interactive targets.
            assert_eq!(layout.hit_test(&state, 0, 0), None);
            assert_eq!(layout.week_cells.is_none(), options.hide_week_numbers);
            for week in layout.week_cells.iter().flatten() {
                let (x, y) = ((week.left + week.right) / 2, (week.top + week.bottom) / 2);
                assert_eq!(layout.hit_test(&state, x, y), None);
            }
        }

        // Higher DPI yields strictly larger dimensions.
        let s96 = CalendarLayout::for_dpi(96).size;
        let s144 = CalendarLayout::for_dpi(144).size;
        let s192 = CalendarLayout::for_dpi(192).size;
        assert!(s96.width < s144.width && s144.width < s192.width);
        assert!(s96.height < s144.height && s144.height < s192.height);
    }

    #[test]
    fn placement_covers_all_four_taskbar_sides_and_second_clock() {
        let size = CalendarLayout::for_dpi(96).size;
        let gap = scale_dip(POPUP_GAP_DIP, 96);

        // Bottom taskbar: primary clock (right) and second clock (left).
        let work_bottom = rect(0, 0, 1920, 1032);
        let right_clock = rect(1838, 1032, 74, 48);
        let p_right = place_popup(right_clock, work_bottom, size, gap);
        assert!(work_bottom.contains(p_right));
        assert!(!intersects(p_right, right_clock));
        assert_eq!(p_right.bottom(), right_clock.top() - gap);
        assert_eq!(p_right.right(), right_clock.right());

        let left_clock = rect(0, 1032, 74, 48);
        let p_left = place_popup(left_clock, work_bottom, size, gap);
        assert!(work_bottom.contains(p_left));
        assert!(!intersects(p_left, left_clock));
        assert_eq!(p_left.bottom(), left_clock.top() - gap);
        assert_eq!(p_left.left(), left_clock.left());

        // Top taskbar: primary clock (right) and second clock (left).
        let work_top = rect(0, 48, 1920, 1032);
        let top_right = rect(1838, 0, 74, 48);
        let p_top_right = place_popup(top_right, work_top, size, gap);
        assert!(work_top.contains(p_top_right));
        assert!(!intersects(p_top_right, top_right));
        assert_eq!(p_top_right.top(), top_right.bottom() + gap);
        assert_eq!(p_top_right.right(), top_right.right());

        let top_left = rect(0, 0, 74, 48);
        let p_top_left = place_popup(top_left, work_top, size, gap);
        assert!(work_top.contains(p_top_left));
        assert_eq!(p_top_left.top(), top_left.bottom() + gap);
        assert_eq!(p_top_left.left(), top_left.left());

        // Left taskbar: bottom clock and second top clock.
        let work_left = rect(64, 0, 1856, 1080);
        let left_bar_bottom = rect(0, 1020, 64, 48);
        let p_lb = place_popup(left_bar_bottom, work_left, size, gap);
        assert!(work_left.contains(p_lb));
        assert!(!intersects(p_lb, left_bar_bottom));
        assert_eq!(p_lb.left(), left_bar_bottom.right() + gap);
        assert_eq!(p_lb.bottom(), left_bar_bottom.bottom());

        let left_bar_top = rect(0, 12, 64, 48);
        let p_lt = place_popup(left_bar_top, work_left, size, gap);
        assert!(work_left.contains(p_lt));
        assert_eq!(p_lt.left(), left_bar_top.right() + gap);
        assert_eq!(p_lt.top(), left_bar_top.top());

        // Right taskbar: bottom clock and second top clock.
        let work_right = rect(0, 0, 1856, 1080);
        let right_bar_bottom = rect(1856, 1020, 64, 48);
        let p_rb = place_popup(right_bar_bottom, work_right, size, gap);
        assert!(work_right.contains(p_rb));
        assert!(!intersects(p_rb, right_bar_bottom));
        assert_eq!(p_rb.right(), right_bar_bottom.left() - gap);
        assert_eq!(p_rb.bottom(), right_bar_bottom.bottom());

        let right_bar_top = rect(1856, 12, 64, 48);
        let p_rt = place_popup(right_bar_top, work_right, size, gap);
        assert!(work_right.contains(p_rt));
        assert_eq!(p_rt.right(), right_bar_top.left() - gap);
        assert_eq!(p_rt.top(), right_bar_top.top());
    }

    #[test]
    fn placement_handles_off_taskbar_clocks_negative_monitors_and_mixed_dpi() {
        // Off-taskbar clock at top of screen (taskbar is at bottom).
        let work = rect(0, 0, 1920, 1032);
        let size_96 = CalendarLayout::for_dpi(96).size;
        let gap_96 = scale_dip(POPUP_GAP_DIP, 96);
        let screen_top_clock = rect(1838, 0, 74, 48);
        let p_screen_top = place_popup(screen_top_clock, work, size_96, gap_96);
        assert!(work.contains(p_screen_top));
        assert!(!intersects(p_screen_top, screen_top_clock));
        assert_eq!(p_screen_top.top(), screen_top_clock.bottom() + gap_96);

        // Off-taskbar clock at bottom of screen (taskbar is at top).
        let work_top_bar = rect(0, 48, 1920, 1032);
        let screen_bottom_clock = rect(1838, 1032, 74, 48);
        let p_screen_bottom = place_popup(screen_bottom_clock, work_top_bar, size_96, gap_96);
        assert!(work_top_bar.contains(p_screen_bottom));
        assert!(!intersects(p_screen_bottom, screen_bottom_clock));
        assert_eq!(p_screen_bottom.bottom(), screen_bottom_clock.top() - gap_96);

        // Secondary monitor with negative coordinates at 200% DPI (192 DPI).
        let size_192 = CalendarLayout::for_dpi(192).size;
        let gap_192 = scale_dip(POPUP_GAP_DIP, 192);
        let neg_work = rect(-3840, -2160, 3840, 2064);
        let neg_clock = rect(-164, -96, 148, 96);
        let p_neg = place_popup(neg_clock, neg_work, size_192, gap_192);
        assert!(neg_work.contains(p_neg));
        assert!(!intersects(p_neg, neg_clock));
        assert_eq!(p_neg.width(), size_192.width);
        assert_eq!(p_neg.height(), size_192.height);
        assert_eq!(p_neg.bottom(), neg_clock.top() - gap_192);
        assert_eq!(p_neg.right(), neg_clock.right());

        // Tiny work area clamps popup size without panicking.
        let tiny_work = rect(0, 0, 100, 100);
        let tiny_anchor = rect(50, 100, 40, 20);
        let p_tiny = place_popup(tiny_anchor, tiny_work, size_192, gap_192);
        assert!(tiny_work.contains(p_tiny));
        assert_eq!(p_tiny.width(), 100);
        assert_eq!(p_tiny.height(), 100);
    }

    #[test]
    fn tab_walks_every_control_in_reading_order_without_changing_the_date() {
        let mut state = CalendarState::new(d(2026, 12, 27));
        let before = state;
        let mut focus = Focus::default();
        assert_eq!(focus, Focus::Grid);
        let mut press = |focus: &mut Focus, key| {
            let options = CalendarOptions::default();
            assert_eq!(
                handle_key(&mut state, focus, key, false, options),
                PopupOutcome::Repaint
            );
            *focus
        };
        use Focus::{Copy, Grid, NextMonth, PreviousMonth, Today};
        for expected in [Today, Copy, PreviousMonth, NextMonth, Grid] {
            assert_eq!(press(&mut focus, Key::Tab), expected);
        }
        for expected in [NextMonth, PreviousMonth, Copy, Today, Grid] {
            assert_eq!(press(&mut focus, Key::BackTab), expected);
        }
        assert_eq!(state, before);
    }

    #[test]
    fn date_keys_need_the_grid_and_enter_and_space_need_a_button() {
        let start = CalendarState::new(d(2026, 12, 9));
        let press = |mut focus, key| {
            let mut state = start;
            let outcome = handle_key(
                &mut state,
                &mut focus,
                key,
                false,
                CalendarOptions::default(),
            );
            (outcome, state.selected(), focus)
        };
        use Key::{Down, End, Enter, Home, Left, PageDown, PageUp, Right, Space, Up};
        for focus in [
            Focus::PreviousMonth,
            Focus::NextMonth,
            Focus::Today,
            Focus::Copy,
        ] {
            for key in [Left, Right, Up, Down, Home, End, PageUp, PageDown] {
                assert_eq!(
                    press(focus, key),
                    (PopupOutcome::Ignored, start.selected(), focus),
                    "{focus:?} {key:?}"
                );
            }
        }
        for key in [Enter, Space] {
            assert_eq!(press(Focus::Grid, key).0, PopupOutcome::Ignored);
            assert_eq!(
                press(Focus::PreviousMonth, key),
                (
                    PopupOutcome::Repaint,
                    start.selected(),
                    Focus::PreviousMonth
                )
            );
            // Already on today.
            let mut state = CalendarState::new(d(2026, 12, 27));
            let mut focus = Focus::Today;
            assert_eq!(
                handle_key(
                    &mut state,
                    &mut focus,
                    key,
                    false,
                    CalendarOptions::default()
                ),
                PopupOutcome::Ignored
            );
            state.apply(CalendarMove::NextMonth);
            handle_key(
                &mut state,
                &mut focus,
                key,
                false,
                CalendarOptions::default(),
            );
            assert_eq!(state.selected(), d(2026, 12, 27));
        }
        // Escape and T belong to the window.
        for focus in Focus::ORDER {
            assert_eq!(press(focus, Key::Escape).0, PopupOutcome::Close);
            let mut state = CalendarState::new(d(2026, 12, 27));
            state.apply(CalendarMove::NextMonth);
            let mut now = focus;
            handle_key(
                &mut state,
                &mut now,
                Key::Today,
                false,
                CalendarOptions::default(),
            );
            assert_eq!((state.selected(), now), (d(2026, 12, 27), focus));
        }
    }

    /// Keeps what it is given, or refuses.
    #[derive(Default)]
    struct FakeClipboard {
        texts: Vec<String>,
        refuse: Option<ClipboardError>,
    }
    impl Clipboard for FakeClipboard {
        fn set_text(&mut self, text: &str) -> Result<(), ClipboardError> {
            match self.refuse {
                Some(error) => Err(error),
                None => {
                    self.texts.push(text.into());
                    Ok(())
                }
            }
        }
    }

    fn format(source: &str) -> CompiledFormat {
        CompiledFormat::parse(source).unwrap()
    }

    #[test]
    fn only_ctrl_c_and_the_copy_button_ask_for_a_copy() {
        let start = CalendarState::new(d(2026, 12, 9));
        for focus in Focus::ORDER {
            let (mut state, mut now) = (start, focus);
            assert_eq!(
                handle_key(
                    &mut state,
                    &mut now,
                    Key::Copy,
                    true,
                    CalendarOptions::default()
                ),
                PopupOutcome::Copy
            );
            assert_eq!((state, now), (start, focus), "nothing moves");
            for key in [Key::Enter, Key::Space] {
                let (mut state, mut now) = (start, focus);
                let copies =
                    handle_key(&mut state, &mut now, key, false, CalendarOptions::default())
                        == PopupOutcome::Copy;
                assert_eq!(copies, focus == Focus::Copy, "{focus:?} {key:?}");
            }
        }
        let mut state = start;
        assert_eq!(
            handle_click(&mut state, HitTarget::Copy),
            PopupOutcome::Copy
        );
        // Selecting a day, by key or click, only selects it.
        let mut focus = Focus::Grid;
        for outcome in [
            handle_key(
                &mut state,
                &mut focus,
                Key::Right,
                false,
                CalendarOptions::default(),
            ),
            handle_click(
                &mut state,
                HitTarget::Day {
                    month: 0,
                    row: 2,
                    col: 2,
                },
            ),
        ] {
            assert_eq!(outcome, PopupOutcome::Repaint);
        }
    }

    #[test]
    fn what_is_shown_is_what_every_preset_copies() {
        for preset in clock_core::format::PRESETS {
            let mut day = DayLine::new(&format(preset.format), d(2026, 10, 13));
            let mut clipboard = FakeClipboard::default();
            assert_eq!((day.status(), day.button_label()), ("", "Copy"));
            day.copy(&mut clipboard);
            let expected = if preset.format.contains("%d/") {
                "2642.2\n13/10/2026"
            } else {
                "2642.2"
            };
            // The clipboard takes CR LF between lines.
            assert_eq!(
                clipboard.texts,
                [expected.replace('\n', "\r\n")],
                "{}",
                preset.name
            );
            assert_eq!(day.shown(), expected, "{}", preset.name);
            assert_eq!(
                (day.status(), day.button_label()),
                ("Copied to the clipboard.", "Copied")
            );
        }
    }

    #[test]
    fn long_text_is_cut_in_the_box_only() {
        let long = format("%A\n%d %B\n%Y\nweek %V");
        let mut day = DayLine::new(&long, d(2026, 10, 13));
        assert_eq!(day.shown(), "Tuesday\n13 October \u{2026}");
        let mut clipboard = FakeClipboard::default();
        day.copy(&mut clipboard);
        assert_eq!(
            clipboard.texts,
            ["Tuesday\r\n13 October\r\n2026\r\nweek 42"]
        );
        // Two lines fit as they are.
        let day = DayLine::new(&format("%A\n%Y"), d(2026, 10, 13));
        assert_eq!(day.shown(), "Tuesday\n2026");
        // A line too wide for the box is left to the drawing, whole here.
        let wide = "%A ".repeat(85);
        let day = DayLine::new(&format(&wide), d(2026, 10, 13));
        assert_eq!(day.shown(), day.text());
    }

    #[test]
    fn a_copy_result_lasts_until_the_text_changes() {
        let iso = format("%g%V.%u");
        let mut day = DayLine::new(&iso, d(2026, 10, 13));
        let mut clipboard = FakeClipboard::default();
        day.copy(&mut clipboard);
        // Same day, or another format with the same text: still copied.
        day.follow(&iso, d(2026, 10, 13));
        day.reformat(&format("%g%V.%u\n%H:%M"));
        assert_eq!(day.button_label(), "Copied");
        day.reformat(&format("%A"));
        assert_eq!((day.text(), day.button_label()), ("Tuesday", "Copy"));
        day.copy(&mut clipboard);
        day.follow(&iso, d(2026, 10, 14));
        assert_eq!((day.text(), day.copied()), ("2642.3", None));
        assert_eq!(day.attempts(), 2, "so the next copy is announced too");
    }

    #[test]
    fn a_failed_copy_says_why_and_what_became_of_the_clipboard() {
        for (fault, replaced, message) in [
            (
                ClipboardFault::Busy,
                false,
                "The clipboard is in use.\nNothing was copied.",
            ),
            (
                ClipboardFault::OutOfMemory,
                false,
                "Copying failed.\nThe clipboard is unchanged.",
            ),
            (
                ClipboardFault::Rejected,
                true,
                "Copying failed.\nThe clipboard was cleared.",
            ),
        ] {
            let mut day = DayLine::new(&format("%g%V.%u"), d(2026, 10, 13));
            day.copy(&mut FakeClipboard {
                refuse: Some(ClipboardError { fault, replaced }),
                ..Default::default()
            });
            assert_eq!((day.status(), &*day.shown()), (message, message));
            assert_eq!(day.button_label(), "Copy");
            // Trying again can succeed, and shows the day again.
            day.copy(&mut FakeClipboard::default());
            assert_eq!(&*day.shown(), "2642.2");
        }
    }

    #[test]
    fn keyboard_and_mouse_handlers_drive_state_and_close_on_escape() {
        let mut focus = Focus::Grid;
        let mut state = CalendarState::new(d(2026, 12, 27));
        assert_eq!(
            handle_key(
                &mut state,
                &mut focus,
                Key::Escape,
                false,
                CalendarOptions::default()
            ),
            PopupOutcome::Close
        );

        assert_eq!(
            handle_key(
                &mut state,
                &mut focus,
                Key::Right,
                false,
                CalendarOptions::default()
            ),
            PopupOutcome::Repaint
        );
        assert_eq!(state.selected(), d(2026, 12, 28));

        assert_eq!(
            handle_key(
                &mut state,
                &mut focus,
                Key::PageUp,
                false,
                CalendarOptions::default()
            ),
            PopupOutcome::Repaint
        );
        assert_eq!(state.selected(), d(2026, 11, 28));

        assert_eq!(
            handle_key(
                &mut state,
                &mut focus,
                Key::PageDown,
                true,
                CalendarOptions::default()
            ),
            PopupOutcome::Repaint
        );
        assert_eq!(state.selected(), d(2027, 11, 28));

        assert_eq!(
            handle_click(&mut state, HitTarget::Today),
            PopupOutcome::Repaint
        );
        assert_eq!(state.selected(), d(2026, 12, 27));
        assert_eq!(
            handle_click(&mut state, HitTarget::Today),
            PopupOutcome::Ignored
        );

        // Clicking a leading/trailing day in the 6-week grid switches month.
        assert_eq!(
            handle_click(
                &mut state,
                HitTarget::Day {
                    month: 0,
                    row: 0,
                    col: 0,
                }
            ),
            PopupOutcome::Repaint
        );
        assert_eq!(state.selected(), d(2026, 11, 30));
        assert_eq!(state.shown().month(), Month::November);

        // Clicking an out-of-range trailing day in MAX_YEAR-12 is ignored.
        let mut at_end = CalendarState::new(max_date());
        let trailing = at_end
            .grid()
            .weeks
            .iter()
            .enumerate()
            .find_map(|(r, w)| {
                w.days
                    .iter()
                    .enumerate()
                    .find(|(_, day)| !day.in_range)
                    .map(|(c, _)| (r, c))
            })
            .expect("MAX_YEAR-12 has trailing out-of-range days");
        assert_eq!(
            handle_click(
                &mut at_end,
                HitTarget::Day {
                    month: 0,
                    row: trailing.0,
                    col: trailing.1
                }
            ),
            PopupOutcome::Ignored
        );
        assert_eq!(at_end.selected(), max_date());
    }

    #[test]
    fn the_tall_views_have_their_size_whatever_month_they_show() {
        use CalendarSpacing::{Comfortable, Compact, Large};
        use CalendarView::{Continuous, Stacked};
        // The sizes at 100%, as the website and the desktop checks have them.
        for (view, spacing, hide_week_numbers, width, height) in [
            (Continuous, Compact, false, 300, 402),
            (Continuous, Comfortable, false, 326, 464),
            (Continuous, Large, false, 422, 614),
            (Continuous, Compact, true, 260, 402),
            (Continuous, Comfortable, true, 286, 464),
            (Continuous, Large, true, 370, 614),
            (Stacked, Compact, false, 280, 468),
            (Stacked, Comfortable, false, 302, 542),
            (Stacked, Large, false, 392, 716),
            (Stacked, Compact, true, 240, 468),
            (Stacked, Comfortable, true, 262, 542),
            (Stacked, Large, true, 340, 716),
        ] {
            let options = CalendarOptions {
                spacing,
                hide_week_numbers,
                view,
                ..Default::default()
            };
            let size = CalendarLayout::new(96, options).size;
            assert_eq!((size.width, size.height), (width, height), "{view:?}");
        }
        // Without the other parts, as they are screenshotted.
        for (view, width, height) in [(Continuous, 260, 334), (Stacked, 240, 400)] {
            let options = CalendarOptions {
                spacing: Compact,
                hide_week_numbers: true,
                hide_today: true,
                hide_selected_day: true,
                view,
            };
            let size = CalendarLayout::new(96, options).size;
            assert_eq!((size.width, size.height), (width, height), "{view:?}");
        }
    }

    #[test]
    fn rows_and_headings_fill_ten_rows_without_overlap_in_every_month() {
        for (dpi, options) in every_layout() {
            if !options.view.is_tall() {
                continue;
            }
            let layout = CalendarLayout::new(dpi, options);
            // Months of four, five and six rows, and the ends of the range.
            for today in [
                d(2027, 2, 10),
                d(2026, 12, 27),
                d(2026, 8, 15),
                clock_core::calendar::min_date(),
                max_date(),
            ] {
                let state = state_of(&layout, today);
                let mut bottom = layout.weekday_headers[0].bottom;
                for slot in 0..state.grids() {
                    if options.view == CalendarView::Stacked {
                        let heading = layout.heading_rect(&state, slot);
                        assert!(heading.top >= bottom, "{dpi} {options:?} {today}");
                        assert!(heading.right <= layout.size.width);
                        bottom = heading.bottom;
                    }
                    for row in 0..state.grid_rows(slot) {
                        let cell = layout.day_rect(&state, slot, row, 0);
                        assert!(cell.top >= bottom, "{dpi} {options:?} {today}");
                        assert_eq!(
                            layout.week_rect(&state, slot, row).map(|week| week.top),
                            (!options.hide_week_numbers).then_some(cell.top)
                        );
                        bottom = cell.bottom;
                    }
                }
                // The same place for the last row in every month.
                let below = layout
                    .footer_divider_y
                    .unwrap_or(layout.size.height - layout.header_title.top);
                assert!(bottom <= below && below - bottom <= layout.header_title.top);
            }
            // The strip is beside the days, clear of the week numbers.
            if let Some(strip) = layout.strip {
                let first = layout.week_header.unwrap_or(layout.weekday_headers[0]);
                assert!(strip.right < first.left, "{dpi} {options:?}");
                assert_eq!(strip.left, layout.header_title.left);
                assert_eq!(strip.top, layout.day_cells[0][0].top);
                assert_eq!(strip.height(), 10 * layout.day_cells[0][0].height());
            } else {
                assert_eq!(options.view, CalendarView::Stacked);
            }
        }
    }

    /// An estimate for any host; `native` measures with DirectWrite on Windows.
    #[test]
    fn the_short_month_names_fit_two_rows_of_the_strip() {
        for (dpi, options) in every_layout() {
            if options.view != CalendarView::Continuous {
                continue;
            }
            let layout = CalendarLayout::new(dpi, options);
            let font = font_size_px(calendar_fonts(options.spacing).caption, dpi).unwrap();
            // The shortest part, less the insets it is drawn with.
            let rect = layout.span_rect(0, 2).unwrap();
            let length = (rect.height() - 4 * layout.border_px) as f32;
            assert!(rect.width() as f32 >= font * 1.34, "{dpi} {options:?}");
            // "Jan 2027" is the longest: in Selawik, which has Segoe UI's widths,
            // 0.49 em a character, more when bold.
            assert!(length >= 8.0 * font * 0.52, "{dpi} {options:?}: {length}");
        }
        let month = |year, month| YearMonth::of(d(year, month, 1));
        assert_eq!(
            span_labels(&DateNames::ENGLISH, month(2026, 12)),
            ["December 2026", "Dec"]
        );
        assert_eq!(
            span_labels(&DateNames::ENGLISH, month(2027, 1)),
            ["January 2027", "Jan 2027"]
        );
        assert_eq!(
            span_labels(&DateNames::ENGLISH, month(1899, 12)),
            ["December 1899", "Dec"]
        );
    }

    #[test]
    fn a_tall_view_that_does_not_fit_becomes_one_month_then_smaller() {
        use CalendarSpacing::{Comfortable, Compact, Large};
        use CalendarView::{Continuous, Month, Stacked};
        let fitted = |view, spacing, dpi: u32, height| {
            let options = CalendarOptions {
                spacing,
                view,
                ..Default::default()
            };
            let bar = scale_dip(48, dpi);
            let work = rect(0, 0, 1920, height);
            let clock = rect(1800, height, 100, bar);
            let layout = CalendarLayout::fitting(dpi, options, clock, work);
            (layout.options.view, layout.options.spacing)
        };
        // The window and the gap of 8, to the pixel.
        assert_eq!(
            fitted(Stacked, Comfortable, 96, 550),
            (Stacked, Comfortable)
        );
        assert_eq!(fitted(Stacked, Comfortable, 96, 549), (Month, Comfortable));
        assert_eq!(
            fitted(Continuous, Comfortable, 96, 472),
            (Continuous, Comfortable)
        );
        assert_eq!(
            fitted(Continuous, Comfortable, 96, 471),
            (Month, Comfortable)
        );
        // A Full HD display at 100% and 200%, above a taskbar.
        assert_eq!(fitted(Stacked, Large, 96, 1032), (Stacked, Large));
        assert_eq!(fitted(Stacked, Comfortable, 192, 984), (Month, Comfortable));
        assert_eq!(
            fitted(Continuous, Comfortable, 192, 984),
            (Continuous, Comfortable)
        );
        assert_eq!(fitted(Stacked, Compact, 192, 984), (Stacked, Compact));
        // Not even one large month: the chosen view is gone before the spacing.
        assert_eq!(fitted(Stacked, Large, 96, 460), (Month, Comfortable));
    }

    /// The months moved by `parts`, sent `gap` milliseconds apart from `from` on.
    fn swipe(wheel: &mut MonthWheel, from: Instant, gap: u64, parts: &[i32]) -> i32 {
        let at = |i| from + Duration::from_millis(gap * i as u64);
        let months = parts.iter().enumerate();
        months.map(|(i, part)| wheel.turn(*part, at(i))).sum()
    }

    #[test]
    fn each_notch_of_a_mouse_wheel_is_a_month() {
        let (mut wheel, now) = (MonthWheel::default(), Instant::now());
        // Turned away: the previous month.
        assert_eq!(wheel.turn(120, now), -1);
        assert_eq!(wheel.turn(-120, now), 1);
        assert_eq!(wheel.turn(-360, now), 3);
        assert_eq!(wheel.turn(0, now), 0);
        assert_eq!(swipe(&mut wheel, now, 5, &[-120; 6]), 6);
        // A finer wheel, turned slowly: parts add up.
        assert_eq!(swipe(&mut wheel, now, 400, &[-30, -30, -30, -30]), 2);
        // The most a message can hold.
        let mut wheel = MonthWheel::default();
        assert_eq!(wheel.turn(i32::from(i16::MIN), now), 1);
    }

    #[test]
    fn a_swipe_on_a_touchpad_is_one_month_however_far_it_coasts() {
        const SWIPE: [i32; 18] = [
            -4, -18, -45, -90, -120, -110, -80, -60, -45, -33, -25, -18, -13, -9, -6, -4, -2, -1,
        ];
        let (mut wheel, now) = (MonthWheel::default(), Instant::now());
        let later = |ms| now + Duration::from_millis(ms);
        assert_eq!(swipe(&mut wheel, now, 16, &SWIPE), 1);
        // The next one right after it, while the first still coasts, and back.
        assert_eq!(swipe(&mut wheel, later(300), 16, &SWIPE), 1);
        assert_eq!(swipe(&mut wheel, later(600), 16, &SWIPE.map(|d| -d)), -1);
        // A touch moves nothing; a short swipe is a month too.
        assert_eq!(swipe(&mut wheel, later(2000), 16, &[-5, -10, -5]), 0);
        assert_eq!(swipe(&mut wheel, later(3000), 16, &[-10, -25, -20, -8]), 1);
    }

    #[test]
    fn browsing_selects_nothing_until_a_key_or_a_click() {
        let options = CalendarOptions::default();
        let january = YearMonth::from_date(d(2027, 1, 1));
        for target in [HitTarget::NextMonth, HitTarget::PrevMonth] {
            let mut state = CalendarState::new(d(2026, 12, 27));
            assert_eq!(handle_click(&mut state, target), PopupOutcome::Repaint);
            assert_eq!(state.selected(), d(2026, 12, 27));
            assert_ne!(state.shown(), YearMonth::from_date(state.selected()));
        }
        let mut browsed = CalendarState::new(d(2026, 12, 27));
        handle_click(&mut browsed, HitTarget::NextMonth);
        assert_eq!(browsed.shown(), january);
        for (key, day) in [
            (Key::Enter, d(2027, 1, 27)),
            (Key::Space, d(2027, 1, 27)),
            (Key::Right, d(2027, 1, 28)),
            (Key::PageDown, d(2027, 2, 27)),
            (Key::Today, d(2026, 12, 27)),
        ] {
            let (mut state, mut focus) = (browsed, Focus::Grid);
            let outcome = handle_key(&mut state, &mut focus, key, false, options);
            assert_eq!(outcome, PopupOutcome::Repaint, "{key:?}");
            assert_eq!(state.selected(), day, "{key:?}");
            assert_eq!(state.shown(), YearMonth::from_date(day), "{key:?}");
        }
    }

    #[test]
    fn the_wheel_moves_months_and_leaves_the_keyboard() {
        for view in CalendarView::ALL {
            let mut state = CalendarState::new(d(2026, 12, 27));
            state.set_view(view);
            assert_eq!(handle_wheel(&mut state, 3), PopupOutcome::Repaint);
            let side_by_side = view == CalendarView::SideBySide;
            // Side by side, the month closest to the selected day.
            let current = d(2027, if side_by_side { 2 } else { 3 }, 27);
            assert_eq!(state.cursor(), current, "{view:?}");
            assert_eq!(state.selected(), d(2026, 12, 27), "{view:?}");
            assert_eq!(handle_wheel(&mut state, -4), PopupOutcome::Repaint);
            // Side by side, December with the selected day is on screen again.
            let current = if side_by_side {
                d(2026, 12, 27)
            } else {
                d(2026, 11, 27)
            };
            assert_eq!(state.cursor(), current, "{view:?}");
            assert_eq!(handle_wheel(&mut state, 0), PopupOutcome::Ignored);
        }
        let mut state = CalendarState::new(max_date());
        assert_eq!(handle_wheel(&mut state, 2), PopupOutcome::Ignored);
        let mut state = CalendarState::new(clock_core::calendar::min_date());
        assert_eq!(handle_wheel(&mut state, -1), PopupOutcome::Ignored);
    }

    #[test]
    fn headings_and_the_day_line_use_the_names_of_the_format() {
        let names = crate::test_names::dutch();
        let month = |year, month| YearMonth::of(d(year, month, 1));
        assert_eq!(
            span_labels(&names, month(2027, 1)),
            ["januari 2027", "jan 2027"]
        );
        assert_eq!(header_title(&names, month(2026, 12)), "december 2026");
        assert_eq!(
            title_labels(&names, month(2026, 12)),
            ["december 2026", "dec 2026"]
        );

        let plain = clock_core::CompiledFormat::parse("%A %d %B").unwrap();
        let mut day = DayLine::new(&plain, d(2026, 10, 13));
        assert_eq!(*day.names(), clock_core::Names::default());
        day.reformat(&plain.with_names(names.clone()));
        assert_eq!(*day.names(), names);
        assert_eq!(&*day.text, "dinsdag 13 oktober");
    }
}
