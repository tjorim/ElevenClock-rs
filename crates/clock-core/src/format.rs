//! Validated, owned datetime formats. A compiled format carries the day and
//! month names it writes, English unless others are given; offsets are
//! snapshots, not timezone rules. A part between `%{` and `%}` is written from
//! the second zone's snapshot. No clock access or expression evaluation is
//! performed.
use crate::{Cadence, ClockText, Names, Times};
use std::{fmt, fmt::Write as _, ops::Range};
use time::{Date, OffsetDateTime};

pub const MAX_INPUT_SCALARS: usize = 256;
pub const MAX_RENDERED_SCALARS: usize = 512;
/// The complete directive allowlist, including the literal-percent escape.
pub const DIRECTIVES: &str = "YyGgmdjHIMSpVuaAbB%";
/// The directives that also accept `-`, which drops the leading zeros (`%-d`).
pub const UNPADDED_DIRECTIVES: &str = "mdjHIMSV";
/// What a token of the second zone writes while there is no time for that zone.
pub const NO_TIME: &str = "--";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FormatErrorKind {
    InputTooLong,
    EmptyLine,
    ControlCharacter,
    IncompleteDirective,
    UnsupportedDirective,
    OutputTooLong,
    /// A `%{` without its `%}`.
    UnclosedPart,
    /// A `%}` without a `%{`.
    UnopenedPart,
    NestedPart,
    /// Nothing but line breaks between `%{` and `%}`.
    EmptyPart,
}

/// Half-open Unicode scalar indices in the ORIGINAL input (not UTF-8 bytes).
/// CRLF occupies two indices. Render failures cover the entire original input;
/// an empty input has span 0..0. Length errors point at the first excess scalar.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FormatError {
    pub kind: FormatErrorKind,
    pub span: Range<usize>,
}
impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:?} at characters {}..{}",
            self.kind, self.span.start, self.span.end
        )
    }
}
impl std::error::Error for FormatError {}

/// One supported directive. `%%` compiles to a literal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Directive {
    Year,
    YearMod100,
    IsoYear,
    IsoYearMod100,
    Month,
    Day,
    DayOfYear,
    Hour,
    Hour12,
    Minute,
    Second,
    AmPm,
    IsoWeek,
    WeekdayFromMonday,
    WeekdayShort,
    WeekdayLong,
    MonthShort,
    MonthLong,
}
impl Directive {
    const fn from_char(c: char) -> Option<Self> {
        Some(match c {
            'Y' => Self::Year,
            'y' => Self::YearMod100,
            'G' => Self::IsoYear,
            'g' => Self::IsoYearMod100,
            'm' => Self::Month,
            'd' => Self::Day,
            'j' => Self::DayOfYear,
            'H' => Self::Hour,
            'I' => Self::Hour12,
            'M' => Self::Minute,
            'S' => Self::Second,
            'p' => Self::AmPm,
            'V' => Self::IsoWeek,
            'u' => Self::WeekdayFromMonday,
            'a' => Self::WeekdayShort,
            'A' => Self::WeekdayLong,
            'b' => Self::MonthShort,
            'B' => Self::MonthLong,
            _ => return None,
        })
    }

    /// Whether `-` can change what it renders; see [`UNPADDED_DIRECTIVES`].
    const fn can_be_unpadded(self) -> bool {
        matches!(
            self,
            Self::Month
                | Self::Day
                | Self::DayOfYear
                | Self::Hour
                | Self::Hour12
                | Self::Minute
                | Self::Second
                | Self::IsoWeek
        )
    }

    /// Whether it says something about the time of day.
    const fn is_time(self) -> bool {
        matches!(
            self,
            Self::Hour | Self::Hour12 | Self::Minute | Self::Second | Self::AmPm
        )
    }

    /// `unpadded` is only set where [`Self::can_be_unpadded`] allows it, and
    /// `genitive` only for a month name.
    fn write(
        self,
        out: &mut dyn fmt::Write,
        at: &OffsetDateTime,
        Style {
            unpadded, genitive, ..
        }: Style,
        names: &Names,
    ) -> fmt::Result {
        let padded = |out: &mut dyn fmt::Write, value: u16, digits: usize| {
            let width = if unpadded { 0 } else { digits };
            write!(out, "{value:0width$}")
        };
        let two = |out: &mut dyn fmt::Write, value: u8| padded(out, value.into(), 2);
        match self {
            Self::Year => write_year(out, at.year()),
            Self::YearMod100 => two(out, at.year().rem_euclid(100) as u8),
            Self::IsoYear => write_year(out, at.to_iso_week_date().0),
            Self::IsoYearMod100 => two(out, at.to_iso_week_date().0.rem_euclid(100) as u8),
            Self::Month => two(out, at.month() as u8),
            Self::Day => two(out, at.day()),
            Self::DayOfYear => padded(out, at.ordinal(), 3),
            Self::Hour => two(out, at.hour()),
            Self::Hour12 => two(out, (at.hour() + 11) % 12 + 1),
            Self::Minute => two(out, at.minute()),
            Self::Second => two(out, at.second()),
            Self::AmPm => out.write_str(names.am_pm(at.hour())),
            Self::IsoWeek => two(out, at.iso_week()),
            Self::WeekdayFromMonday => write!(out, "{}", at.weekday().number_from_monday()),
            Self::WeekdayShort => out.write_str(names.weekday_short(at.weekday())),
            Self::WeekdayLong => out.write_str(names.weekday(at.weekday())),
            Self::MonthShort => out.write_str(names.month_short(at.month(), genitive)),
            Self::MonthLong => out.write_str(names.month(at.month(), genitive)),
        }
    }
}

/// Four digits, zero padded, for years 0 to 9999; otherwise an explicit sign
/// and at least four digits (`-0001`), the established strftime form.
fn write_year(out: &mut dyn fmt::Write, year: i32) -> fmt::Result {
    if (0..=9999).contains(&year) {
        write!(out, "{year:04}")
    } else {
        write!(out, "{year:+05}")
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Piece {
    Literal(String),
    Directive { directive: Directive, style: Style },
}

/// How one directive of a format is written, decided when it is parsed.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct Style {
    unpadded: bool,
    /// A month name on a line that also has `%d`.
    genitive: bool,
    /// Inside `%{` and `%}`: written from the second zone's time.
    second: bool,
}

/// Month names beside a day number take their genitive form.
fn mark_genitive(pieces: &mut [Piece]) {
    let breaks = |piece: &Piece| matches!(piece, Piece::Literal(text) if text.contains('\n'));
    for line in pieces.split_mut(breaks) {
        let dated = line.iter().any(|piece| {
            matches!(
                piece,
                Piece::Directive {
                    directive: Directive::Day,
                    ..
                }
            )
        });
        for piece in line {
            if let Piece::Directive { directive, style } = piece
                && matches!(directive, Directive::MonthShort | Directive::MonthLong)
            {
                style.genitive = dated;
            }
        }
    }
}

/// Characters that strftime dialects put between `%` and the directive. Only a
/// single `-` is supported; the others are read so that the whole token is
/// reported.
const fn is_modifier(c: char) -> bool {
    matches!(c, '-' | '_' | '^' | '#' | ':' | '0'..='9')
}

/// Append a literal scalar, extending the previous literal run.
fn literal(pieces: &mut Vec<Piece>, c: char) {
    match pieces.last_mut() {
        Some(Piece::Literal(text)) => text.push(c),
        _ => pieces.push(Piece::Literal(c.into())),
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompiledFormat {
    pieces: Vec<Piece>,
    cadence: Cadence,
    input_len: usize,
    names: Names,
    uses_second_zone: bool,
}
impl CompiledFormat {
    pub fn parse(input: &str) -> Result<Self, FormatError> {
        let fail = |kind, span| FormatError { kind, span };
        // Bound work before collecting arbitrary input.
        let chars: Vec<_> = input.chars().take(MAX_INPUT_SCALARS + 1).collect();
        if chars.len() > MAX_INPUT_SCALARS {
            return Err(fail(FormatErrorKind::InputTooLong, 256..257));
        }
        let mut pieces = Vec::new();
        let mut cadence = Cadence::Minute;
        let mut i = 0;
        let mut line_start = 0;
        let mut has_content = false;
        // Where the open `%{` is, and whether anything came after it.
        let mut part: Option<(usize, bool)> = None;
        let mut uses_second_zone = false;
        while i < chars.len() {
            let c = chars[i];
            let crlf = c == '\r' && chars.get(i + 1) == Some(&'\n');
            if c == '\n' || crlf {
                let end = i + if crlf { 2 } else { 1 };
                if !has_content {
                    return Err(fail(FormatErrorKind::EmptyLine, line_start..i));
                }
                literal(&mut pieces, '\n');
                has_content = false;
                line_start = end;
                i = end;
                continue;
            }
            if c.is_control() {
                return Err(fail(FormatErrorKind::ControlCharacter, i..i + 1));
            }
            if c == '%' {
                let mut end = i + 1;
                while chars.get(end).copied().is_some_and(is_modifier) {
                    end += 1;
                }
                let modifiers = &chars[i + 1..end];
                // Modifiers with nothing, or only a line break, after them are
                // an unfinished token; the break is not part of it.
                let Some(&directive) = chars
                    .get(end)
                    .filter(|c| modifiers.is_empty() || !c.is_control())
                else {
                    return Err(fail(FormatErrorKind::IncompleteDirective, i..end));
                };
                if modifiers.is_empty() && matches!(directive, '{' | '}') {
                    let token = i..end + 1;
                    match (directive, part) {
                        ('{', None) => part = Some((i, false)),
                        ('{', Some(_)) => return Err(fail(FormatErrorKind::NestedPart, token)),
                        (_, None) => return Err(fail(FormatErrorKind::UnopenedPart, token)),
                        (_, Some((start, false))) => {
                            return Err(fail(FormatErrorKind::EmptyPart, start..end + 1));
                        }
                        (_, Some(_)) => part = None,
                    }
                    uses_second_zone = true;
                    // The marks themselves write nothing, so a line needs more.
                    i = end + 1;
                    continue;
                }
                let unpadded = modifiers == ['-'];
                match Directive::from_char(directive) {
                    Some(directive)
                        if modifiers.is_empty() || (unpadded && directive.can_be_unpadded()) =>
                    {
                        if directive == Directive::Second {
                            cadence = Cadence::Second;
                        }
                        pieces.push(Piece::Directive {
                            directive,
                            style: Style {
                                unpadded,
                                genitive: false,
                                second: part.is_some(),
                            },
                        });
                    }
                    None if directive == '%' && modifiers.is_empty() => literal(&mut pieces, '%'),
                    _ => {
                        return Err(fail(FormatErrorKind::UnsupportedDirective, i..end + 1));
                    }
                }
                i = end + 1;
            } else {
                // Always literals, even if they resemble HTML or expressions.
                literal(&mut pieces, c);
                i += 1;
            }
            has_content = true;
            if let Some((_, filled)) = &mut part {
                *filled = true;
            }
        }
        if let Some((start, _)) = part {
            return Err(fail(FormatErrorKind::UnclosedPart, start..start + 2));
        }
        if !has_content {
            return Err(fail(FormatErrorKind::EmptyLine, line_start..chars.len()));
        }
        mark_genitive(&mut pieces);
        Ok(Self {
            pieces,
            cadence,
            input_len: chars.len(),
            names: Names::default(),
            uses_second_zone,
        })
    }

    pub const fn cadence(&self) -> Cadence {
        self.cadence
    }

    /// Whether it has a part for the second zone.
    pub const fn uses_second_zone(&self) -> bool {
        self.uses_second_zone
    }

    /// Whether it writes a day or month name, or AM and PM: what [`Names`] holds.
    pub fn writes_names(&self) -> bool {
        self.pieces.iter().any(|piece| {
            matches!(
                piece,
                Piece::Directive {
                    directive: Directive::AmPm
                        | Directive::WeekdayShort
                        | Directive::WeekdayLong
                        | Directive::MonthShort
                        | Directive::MonthLong,
                    ..
                }
            )
        })
    }

    /// The same format writing `names`. Formats with other names are unequal,
    /// so whatever is kept per format is made again.
    pub fn with_names(mut self, names: Names) -> Self {
        self.names = names;
        self
    }

    /// The names this format writes.
    pub const fn names(&self) -> &Names {
        &self.names
    }

    /// All lines use exactly these supplied snapshots. Without one for the
    /// second zone, its tokens write [`NO_TIME`]. Output bounds include the
    /// normalized newline. Failure returns no partial/truncated clock text.
    pub fn render(&self, now: impl Into<Times>) -> Result<ClockText, FormatError> {
        Ok(ClockText {
            lines: self
                .render_text(now)?
                .split('\n')
                .map(str::to_owned)
                .collect(),
        })
    }

    /// Render as one string with newlines between lines.
    pub fn render_text(&self, now: impl Into<Times>) -> Result<String, FormatError> {
        let now = now.into();
        let mut output = BoundedOutput::default();
        // The snapshot's civil fields are always valid, so the only failure is
        // exceeding the output bound.
        for piece in &self.pieces {
            self.write_piece(&mut output, piece, &now)
                .map_err(|_| self.too_long())?;
        }
        Ok(output.text)
    }

    /// Each line's text of local time (with the text between the tokens) and,
    /// apart from it, of the second zone. The two zones can show any pair of
    /// values, so a worst case has to take the widest of each.
    pub fn render_by_zone(&self, at: OffsetDateTime) -> Result<Vec<[String; 2]>, FormatError> {
        let now = Times {
            local: at,
            second: Some(at),
        };
        let mut lines = vec![<[BoundedOutput; 2]>::default()];
        for piece in &self.pieces {
            let written = match piece {
                Piece::Literal(text) => {
                    text.split('\n').enumerate().try_for_each(|(index, text)| {
                        if index > 0 {
                            lines.push(Default::default());
                        }
                        lines
                            .last_mut()
                            .map_or(Ok(()), |line| line[0].write_str(text))
                    })
                }
                Piece::Directive { style, .. } => lines.last_mut().map_or(Ok(()), |line| {
                    self.write_piece(&mut line[usize::from(style.second)], piece, &now)
                }),
            };
            written.map_err(|_| self.too_long())?;
        }
        Ok(lines
            .into_iter()
            .map(|line| line.map(|part| part.text))
            .collect())
    }

    fn write_piece(&self, out: &mut dyn fmt::Write, piece: &Piece, now: &Times) -> fmt::Result {
        match piece {
            Piece::Literal(text) => out.write_str(text),
            Piece::Directive { directive, style } => {
                match if style.second {
                    now.second
                } else {
                    Some(now.local)
                } {
                    Some(at) => directive.write(out, &at, *style, &self.names),
                    None => out.write_str(NO_TIME),
                }
            }
        }
    }

    fn too_long(&self) -> FormatError {
        FormatError {
            kind: FormatErrorKind::OutputTooLong,
            span: 0..self.input_len,
        }
    }

    /// The lines for a whole day, such as one picked in a calendar: those
    /// without a time token, because a time says nothing about another day.
    /// If none of them has a date, the ISO week date (the first preset). A day
    /// without a time is the same day in the second zone.
    ///
    /// The clock's output bound does not apply: it is there for the taskbar, and
    /// the input bound already limits the result.
    pub fn render_day(&self, date: Date) -> ClockText {
        let at = date.midnight().assume_utc();
        #[derive(Default)]
        struct Line {
            text: String,
            timed: bool,
            dated: bool,
        }
        let mut lines = vec![Line::default()];
        for piece in &self.pieces {
            match piece {
                Piece::Literal(text) => {
                    for (index, part) in text.split('\n').enumerate() {
                        if index > 0 {
                            lines.push(Line::default());
                        }
                        if let Some(line) = lines.last_mut() {
                            line.text.push_str(part);
                        }
                    }
                }
                Piece::Directive { directive, style } => {
                    if let Some(line) = lines.last_mut() {
                        line.timed |= directive.is_time();
                        line.dated |= !directive.is_time();
                        // Writing to a String cannot fail.
                        let _ = directive.write(&mut line.text, &at, *style, &self.names);
                    }
                }
            }
        }
        lines.retain(|line| !line.timed);
        if !lines.iter().any(|line| line.dated) {
            return Self::parse(PRESETS[0].format)
                .expect("the preset is valid and has no time token")
                .render_day(date);
        }
        ClockText {
            lines: lines.into_iter().map(|line| line.text).collect(),
        }
    }

    /// Preview user-supplied samples without reading system time or zone rules.
    pub fn preview(&self, snapshots: &[OffsetDateTime]) -> Vec<Result<ClockText, FormatError>> {
        snapshots
            .iter()
            .map(|snapshot| self.render(*snapshot))
            .collect()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FormatPreset {
    pub name: &'static str,
    pub format: &'static str,
}
pub const PRESETS: [FormatPreset; 4] = [
    FormatPreset {
        name: "ISO week date",
        format: "%g%V.%u",
    },
    FormatPreset {
        name: "Calendar year + ISO week",
        format: "%y%V.%u",
    },
    FormatPreset {
        name: "Time + ISO week date",
        format: "%H:%M\n%g%V.%u",
    },
    FormatPreset {
        name: "Time + ISO week date + date",
        format: "%H:%M\n%g%V.%u\n%d/%m/%Y",
    },
];

/// Parse and preview an editor value using caller-selected timestamps.
/// ```
/// use clock_core::format::preview;
/// use time::{OffsetDateTime, format_description::well_known::Rfc3339};
/// let sample = OffsetDateTime::parse("2027-01-01T12:34:00+01:00", &Rfc3339).unwrap();
/// assert_eq!(preview("%g%V.%u", &[sample]).unwrap()[0].as_ref().unwrap().lines, ["2653.5"]);
/// ```
pub fn preview(
    input: &str,
    snapshots: &[OffsetDateTime],
) -> Result<Vec<Result<ClockText, FormatError>>, FormatError> {
    Ok(CompiledFormat::parse(input)?.preview(snapshots))
}

/// A single formatting pass with a checked sink, including the line separator.
#[derive(Default)]
struct BoundedOutput {
    text: String,
    scalars: usize,
}
impl fmt::Write for BoundedOutput {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        let count = value.chars().count();
        if self.scalars + count > MAX_RENDERED_SCALARS {
            return Err(fmt::Error);
        }
        self.scalars += count;
        self.text.push_str(value);
        Ok(())
    }
}
