# Clock format strings

For anyone writing their own clock format. Type it under **Format** on the **Clock**
page of Settings. A token starts with `%` and is replaced by a part of the date or time.

| Tokens | Meaning |
| --- | --- |
| `%Y`, `%y` | Calendar year, full / two digits |
| `%G`, `%g` | ISO week-year, full / two digits |
| `%m`, `%d` | Month / day, zero padded |
| `%j` | Day of the year, zero padded to three digits (001–366) |
| `%H`, `%I` | Hour, 24 / 12 hour, zero padded |
| `%M`, `%S`, `%p` | Minute / second, zero padded; AM/PM |
| `%V`, `%u` | ISO week 01–53; weekday Monday=1 to Sunday=7 |
| `%a`, `%A` | Abbreviated / full weekday |
| `%b`, `%B` | Abbreviated / full month |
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
second. **Time + ISO week date + date** adds `%d/%m/%Y` on a third.

The [tooltip](../../docs/user-guide.md#the-tooltip) has a format of its own, written the
same way and with the same names and second time zone as the clock.

## A second time zone

`%{` starts a part that shows the time zone chosen under **Second time zone** on the
**Clock** page, and `%}` ends it. `%H:%M / NYC %{%H:%M%}` gives `09:05 / NYC 03:05`. The
text `NYC` is your own: the format does not know which zone you chose.

- Every token works inside, dates and names too, so `%{%a %H:%M%}` also shows the day
  there.
- A format can have more than one part. All use the same zone. A part can cover more than
  one line.
- A part cannot be inside another. A `%{` without its `%}`, a `%}` without a `%{` and a
  part with nothing in it are errors, which Settings points out.
- The two marks show nothing, so a line with only a mark is empty.

Windows applies the daylight saving rules of both zones. While no zone is chosen, or the
saved one is not on this PC, each token in a part shows `--`, so `%{%H:%M%}` shows `--:--`.

A share link carries the parts but not the zone: whoever opens it chooses their own.

## Day and month names

`%a`, `%A`, `%b`, `%B` and `%p` are English. With **Use day and month names from Windows**
on the **Clock** page, they are written as your Windows regional format writes them. The
regional format is the one for dates and times, which can differ from the language of
Windows. Where Windows has no AM/PM text, as for Dutch, German and French, `%p` stays
English.

Some languages, such as Polish and Czech, write a month differently beside a day number:
*grudzień* alone, but *28 grudnia*. A `%b` or `%B` takes that form (the genitive) when the
same line of the format also has `%d` or `%-d`, before or after it. A day number on another
line does not count, and neither does `%j`.

The rest of the format stays as you typed it: the order of the parts and the text between
them. Right-to-left names, such as Arabic and Hebrew, are read from right to left within
that. A share link carries the format only, so the names follow the switch of whoever opens
it. The preview of the website's editor always shows English names.

## A day without a time

A day that you pick in the calendar has no time, so it is the same day in the second time
zone: a date inside `%{` and `%}` shows the day you picked. Lines of your format with a time token
(`%H`, `%I`, `%M`, `%S`, `%p`, with or without the `-`) are left out, also when the line has
a date as well. The other lines stay in order, with the text beside a date included.
`%%H` shows a literal `%H` and is not a time token. If no line with a date is left, you get
the ISO week date `%g%V.%u`.
