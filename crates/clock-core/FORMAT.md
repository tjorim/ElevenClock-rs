# Clock format strings

| Tokens | Meaning |
| --- | --- |
| `%Y`, `%y` | Calendar year, full / two digits |
| `%G`, `%g` | ISO week-year, full / two digits |
| `%m`, `%d` | Month / day, zero padded |
| `%j` | Day of the year, zero padded to three digits (001–366) |
| `%H`, `%I` | Hour, 24 / 12 hour, zero padded |
| `%M`, `%S`, `%p` | Minute / second, zero padded; English AM/PM |
| `%V`, `%u` | ISO week 01–53; weekday Monday=1 to Sunday=7 |
| `%a`, `%A` | English abbreviated / full weekday |
| `%b`, `%B` | English abbreviated / full month |
| `%%` | Literal percent |

A `-` after the `%` drops the leading zeros: `%-d`, `%-m`, `%-j`, `%-H`, `%-I`, `%-M`,
`%-S` and `%-V` (`%-d/%-m` gives `7/3`, `%-H:%M` gives `9:05` and `0:05`). It is accepted
on these eight only. Text with these tokens changes width, for example from `9:59` to
`10:00`; the app checks the fit against the widest values.

Literal Unicode is supported. LF or CRLF separates nonempty lines; there is no fixed line-count cap.
CRLF is normalized to LF. Other controls, empty input/lines, other modifiers and every
unlisted directive are rejected. Spaces are literal content, not trimmed.
Input is at most 256 Unicode scalars **before** normalization. Output is at
most 512 scalars **including** the normalized separator. A single checked
formatting pass produces all lines from the supplied snapshot. Overflow
returns an error, never truncated text. Each directive is rendered by this crate
from the snapshot's calendar fields, not by a library formatter
([ADR 0005](../../docs/adr/0005-date-time-library.md)). Years outside 0–9999
keep an explicit sign and at least four digits (`-0001`); `%y` and `%g` are the
Euclidean remainder (`99` for year −1).

| Date | ISO week date `%g%V.%u` | Calendar year + ISO week `%y%V.%u` |
| --- | --- | --- |
| 2026-10-13 | 2642.2 | 2642.2 |
| 2027-01-01 | 2653.5 | 2753.5 |
| 2027-01-04 | 2701.1 | 2701.1 |
| 2025-12-29 | 2601.1 | 2501.1 |

The third preset, **Time + ISO week date**, is `%H:%M\n%g%V.%u` (an actual
newline in its stored value). All month/weekday names are English initially.

## A day without a time

`CompiledFormat::render_day(date)` is the text for a day picked in the calendar. It
drops every line that holds a time token (`%H`, `%I`, `%M`, `%S`, `%p`, padded or not), even
one that also shows the date. The other lines stay in order, with text beside
a date included. `%%H` is a literal `%H`, not a time token. If no line with a date is left,
the result is the ISO week date `%g%V.%u`. The 512-scalar output bound of the clock does not apply.
