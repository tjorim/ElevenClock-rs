# Clock format strings

For anyone writing their own clock format. Type it under **Format** on the **Date and time**
page of Settings. A token starts with `%` and is replaced by a part of the date or time.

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

Any other text is shown as you type it, spaces included. Press Enter for another line; a
line cannot be empty. A format can be at most 256 characters long, and the text it makes at
most 512; a longer one is refused, never cut off. A `%` followed by anything else than the
tokens above is an error, which Settings points out.

| Date | ISO week date `%g%V.%u` | Calendar year + ISO week `%y%V.%u` |
| --- | --- | --- |
| 2026-10-13 | 2642.2 | 2642.2 |
| 2027-01-01 | 2653.5 | 2753.5 |
| 2027-01-04 | 2701.1 | 2701.1 |
| 2025-12-29 | 2601.1 | 2501.1 |

The preset **Time + ISO week date** shows `%H:%M` on the first line and `%g%V.%u` on the
second. Month and weekday names are in English.

## A day without a time

A day that you pick in the calendar has no time. Lines of your format with a time token
(`%H`, `%I`, `%M`, `%S`, `%p`, with or without the `-`) are left out, also when the line has
a date as well. The other lines stay in order, with the text beside a date included.
`%%H` shows a literal `%H` and is not a time token. If no line with a date is left, you get
the ISO week date `%g%V.%u`.
