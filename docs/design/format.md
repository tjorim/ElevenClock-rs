# Format strings in the code

For developers. The language itself, with its limits, is described for users in
[format strings](../../crates/clock-core/FORMAT.md).

`clock_core::CompiledFormat::parse` validates and owns its tokens; `render` takes one
`OffsetDateTime`. It does no OS queries, shell, HTML or time arithmetic, and a fixed UTC
offset never implies a time zone rule. Callers supply every snapshot, for previews too.
Each directive is rendered by this crate, not by a library formatter
([ADR 0005](../decisions.md#adr-0005-date-library)). Settings keeps the last valid format when
parsing or rendering fails.

Error spans are half-open indices in **Unicode scalars of the original input**, not bytes
and not the normalized string: CRLF counts as two.

`render_day` is the text for a day picked in the calendar
([a day without a time](../../crates/clock-core/FORMAT.md#a-day-without-a-time)); the
clock's output bound does not apply to it.
