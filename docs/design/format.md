# Format strings in the code

For developers. The language itself, with its limits, is described for users in
[format strings](../../crates/clock-core/FORMAT.md).

`clock_core::CompiledFormat::parse` validates and owns its tokens; `render` takes `Times`:
one `OffsetDateTime` of local time and, for the parts between `%{` and `%}`, one of the
second zone at the same instant. A plain `OffsetDateTime` converts into `Times` without the
second one, and those parts then show `--`, so that a caller cannot show local time as
another zone's. It does no OS queries, shell, HTML or time arithmetic, and a fixed UTC
offset never implies a time zone rule. Callers supply every snapshot, for previews too.
Each directive is rendered by this crate, not by a library formatter
([why](../decisions.md#date-and-time-values)): the `time` library does the calendar
arithmetic, the project owns the text. A year outside 0 to 9999 has a sign and at least four
digits, and `%y` and `%g` take the Euclidean remainder. Every snapshot has valid calendar
fields, so the only render error is a text that is too long. Settings keeps the last valid format when
parsing or rendering fails.

Error spans are half-open indices in **Unicode scalars of the original input**, not bytes
and not the normalized string: CRLF counts as two.

`render_day` is the text for a day picked in the calendar
([a day without a time](../../crates/clock-core/FORMAT.md#a-day-without-a-time)); the
clock's output bound does not apply to it.
