# Format strings in the code

For developers. The language itself is described for users in
[format strings](../../crates/clock-core/FORMAT.md).

`clock_core::CompiledFormat::parse(&str)` validates and owns its tokens.
`render(time::OffsetDateTime)` returns `Result<ClockText, FormatError>`;
`cadence()` returns `Second` when `%S` or `%-S` occurs, otherwise `Minute` (including
literal `%%S` and date-only formats). No mutable time, OS queries, shell, HTML
interpretation, arithmetic or offset-expression compatibility is involved.

Settings can use `format::PRESETS`, `CompiledFormat::preview(&[snapshot])`, or
`format::preview(input, &[snapshot])`. Callers supply today's snapshot and a
New Year example; no implicit current time or zone rules are introduced.
Preview results retain each sample's render error. Preferences keep the last valid
format when parsing/rendering fails; Settings highlights the structured
`FormatError.kind` and `span`.

Error spans are half-open **original-input Unicode scalar indices**, not byte
indices or normalized-string indices. CRLF counts as two source scalars.
Unsupported directives cover the whole token: `%`, any modifier characters
(`-`, `_`, `^`, `#`, `:` and digits) and the next scalar, so `%-A` covers three.
A dangling `%` covers one scalar; modifiers with no directive after them are
also incomplete and cover `%` and the modifiers. Controls/newlines cover their source scalars.
Empty lines have zero-width spans. Input overflow identifies 256..257. Render
errors cover the whole input. Example: `🕒\r\n%Q` has span 3..5.

Amsterdam tests supply explicit +01:00/+02:00 snapshots on both sides of the
2026 spring/fall transitions. A fixed offset never implies a timezone rule.

## Rules

Literal Unicode is supported. LF or CRLF separates nonempty lines; there is no fixed line-count cap.
CRLF is normalized to LF. Other controls, empty input/lines, other modifiers and every
unlisted directive are rejected. Spaces are literal content, not trimmed.
Input is at most 256 Unicode scalars **before** normalization. Output is at
most 512 scalars **including** the normalized separator. A single checked
formatting pass produces all lines from the supplied snapshot. Overflow
returns an error, never truncated text. Each directive is rendered by this crate
from the snapshot's calendar fields, not by a library formatter
([ADR 0005](../adr/0005-date-time-library.md)). Years outside 0–9999
keep an explicit sign and at least four digits (`-0001`); `%y` and `%g` are the
Euclidean remainder (`99` for year −1).

`CompiledFormat::render_day(date)` is the text for a day picked in the calendar; the rule
is in [a day without a time](../../crates/clock-core/FORMAT.md#a-day-without-a-time). The
512-scalar output bound of the clock does not apply to it.

## Development dependencies

Proptest (locked 1.12.0) generates arbitrary Unicode inputs and supported-token
formats with timestamp/offset variation; Criterion (0.8.2, default features off)
measures parsing versus reuse/rendering. Both are development-only and kept
out of the app's normal dependency graph. Both are maintained Rust ecosystem
packages with MIT/Apache-2.0 alternatives.
