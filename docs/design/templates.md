# Clock templates and sharing

Templates carry the clock format and the maximum font size (6–24 pt) and, only when the
sender asks for it, the ElevenClock calendar's layout and colors. Display selection, what a
click opens, login startup, update-check consent, onboarding, update history and organization
configuration stay local. Templates do not contain account identifiers or machine
information, but format literals and a theme's name can contain personal text; the website
explains this before sharing, and Settings says that a link holds any text in the format.

## Website editor

The website's [Design your clock](https://tjorim.github.io/ElevenClock-rs/design/) page
shows the clock on a taskbar with the calendar above it. Its settings are in three tabs:
**Clock**, **Calendar** and **Colors**.

The **Clock** tab starts from a preset or your own format and shows its pieces in order.
Drag pieces into order, click a token below them to add it, and add literal text or a new
line. Selecting a piece exposes **Move earlier**, **Move later** and
**Remove selected**, so dragging is optional and the same work is possible with a
keyboard or on a touch device. Literal percent signs are escaped automatically.
The plain format editor remains available and synchronizes the pieces.

The live browser preview shows the chosen size on a light or dark taskbar; that switch is
for the preview only, as the app takes the color of the real one. Invalid inputs explain
the problem and disable copy/open actions; the preview keeps the last valid clock. **Copy format** copies only the format;
**Copy share link** includes appearance too. **Open in ElevenClock-rs** opens the
app for review when a compatible handler is registered. The app still measures fit
against real taskbar slots and DPI before Apply; the browser cannot establish fit.

**Include the calendar** adds the **Calendar** and **Colors** tabs to **Open in
ElevenClock-rs** and **Copy share link**. It is off at first, so that a link opens in any
version of the app. While your own colors have a mistake, there is no link with them.
Opening a version 2 link on the page fills in those tabs too, and asks before it replaces
edits there; a version 1 link never touches them. In the website's code,
`site/src/scripts/share.js` is the one place that knows what a link carries.

The home page has a small **Try a format** box. Its button opens the design page with the
typed format (`design/#format=…`).

## Links and import behavior

Version 1 uses these forms (the example is `%H:%M`, 9 pt):

```text
https://tjorim.github.io/ElevenClock-rs/#template=1&format=%25H%3A%25M&font=9&theme=taskbar
elevenclock://template?v=1&format=%25H%3A%25M&font=9&theme=taskbar
```

Links name the home page. It sends a usable one on to the design page with the same
fragment. The website fragment is interpreted locally by JavaScript; its template contents
are not part of the HTTP request and there is no upload service or template fetch.
Sharing from the app copies the website form to the clipboard. It sends nothing
until the user shares that link through their chosen service. Opening **Website
editor** is an explicit browser action and puts the current draft in the fragment.

The core parser accepts at most 4,096 UTF-8 bytes, exact supported prefixes, one
supported version, and exactly the format, font and theme fields. The theme is written as
`taskbar`; `system`, `light` and `dark` from older links are accepted and mean the same. Duplicates, unknown
fields, malformed percent/UTF-8 encoding, invalid formats, controls and out-of-range
appearance are rejected. Decoding occurs once. Links cannot select an executable,
file, download, startup action or private helper role. The app's `--template` action
accepts exactly one link argument; extra arguments cannot activate a private role.
Windows may normalize the app URL to `elevenclock://template/?…`; the parser accepts
that single optional trailing slash too, without decoding the payload twice.

Templates are stricter than the format language: they hold at most two nonempty
lines and a format whose estimated expansion fits the rendered-text limit. The
format language itself has no line cap (`crates/clock-core/FORMAT.md`), so a
three-line format can be applied locally but not shared. Settings then says
"Templates support at most two lines." instead of asking the user to fix a valid
format. The website editor enforces the same limits, and
`crates/clock-core/tests/fixtures/template-vectors.json` keeps both in step.

A link received while the app is running is sent to its existing per-user/session
host using synchronous, system-marshalled `WM_COPYDATA` with a one-second send
timeout. The callback bounds and validates the bytes and retains only an owned
template. A one-slot mailbox keeps the newest pending request, and the ordinary
message pump opens/focuses Settings. No pointer survives the callback, no worker
owns a native handle, and no new timer or polling loop is introduced.

The received link is put in the **Template link** field of the Clock page without replacing
existing edits. While a usable link waits there, received or pasted, the page lists what it
would change compared with the draft, so that nothing arrives unannounced. **Review
template** explicitly stages those changes. The clock changes only after the normal validation, fit check,
save and **Apply** path. Cancel discards the imported draft. Unsupported saved
preference versions continue to block Apply, including template imports.

What a click opens is not part of a link. A link with a calendar therefore changes nothing
visible while a click opens the Windows calendar, and the list says so.

## Version 2: the clock and the calendar

The prefixes are those of version 1, with `template=2` or `v=2`. These are a built-in
theme and colors of your own:

```text
elevenclock://template?v=2&format=%25H%3A%25M&font=9&view=month&spacing=comfortable&hide=&calendar=harbor
elevenclock://template?v=2&format=%25H%3A%25M&font=9&view=stacked&spacing=compact&hide=today,weeks&calendar=custom&name=Ocean&background=%230B1D2A&text=%23EEF6FB&muted_text=%239FB6C6&week_numbers=%236FD6C9&today=%23FFC15E&selected=%231F4E73&border=%232C4356&calendar_font=Segoe%20UI&corner_radius=8
```

The fields are written in the order below. Only the last two may be left out of a link
with `calendar=custom`; the fields after `calendar` appear in no other link.

| Field | Value |
| --- | --- |
| `format`, `font` | The clock's format and size, as in version 1. There is no `theme` |
| `view` | `month`, `continuous`, `stacked` or `side_by_side` |
| `spacing` | `compact`, `comfortable` or `large` |
| `hide` | Any of `today`, `selected` and `weeks`, in this order, with commas; may be empty |
| `calendar` | `follow`, `harbor`, `paper`, `forest`, `plum` or `custom` |
| `name` | The theme's name |
| `background`, `text`, `muted_text`, `week_numbers`, `today`, `selected`, `border` | A color as `#RRGGBB`, written in capitals |
| `calendar_font` | Optional. The theme file's `font`; a link's `font` is the clock's size |
| `corner_radius` | Optional, 0 to 12 |

The name, colors, font and radius follow the rules of a
[theme file](../calendar-themes.md), so that any accepted link can become one. Text is
percent-encoded. The values of `view`, `spacing`, `hide` and `calendar` and all numbers
are read only as written above, so that a comma or a field name cannot arrive in
disguise. A theme's name may look like markup or a path: it is text to show, never a
file name as it stands.

Both forms of a design must fit in 4,096 bytes. Very long text outside the Latin
alphabet can exceed that, and then there is no link at all, rather than one that only
the app form can carry.

A design without the calendar is a version 1 link: 0.5.0 and older refuse version 2, so
including the calendar has to be the sender's choice. **Include the calendar** beside
**Copy share link** is that choice; it also applies to **Website editor**.

### Colors of a link become a theme file

Your own colors can only be kept as a [theme file](../calendar-themes.md). **Review
template** holds them in the draft, and **Apply** or **OK** writes the file, so that looking
at a link and cancelling leaves nothing behind. A link is untrusted, so:

- The file name is made from the theme's name: letters and digits, everything else a hyphen,
  at most 40 characters. A device name such as `CON` gets `-theme` added.
- No file is ever overwritten. A file that already says the same is reused, also one you
  renamed; otherwise a taken name gets a number.
- If the file cannot be written, nothing is applied and Settings says why. If the settings
  cannot be saved afterwards, a file made for them is removed again.

A link made from a chosen theme file carries its colors, not its file name.

## Windows link registration

The per-user installer registers `elevenclock:` under
`HKCU\Software\Classes\elevenclock`, with a quoted app path and quoted `%1` passed
after `--template`. It preserves an existing different per-user handler. Uninstall
removes the registration only if its command still exactly belongs to this app.
No HKLM key, elevation, browser setting, or Windows default-app choice is changed.
Registration changes notify the shell through
[`SHChangeNotify`](https://learn.microsoft.com/en-us/windows/win32/api/shlobj_core/nf-shlobj_core-shchangenotify).

The managed copy also has links on by default. The launcher registers them for the
local copy at the first start that finds no record of having done so, after the app has
started. That covers a first deployment and a copy that was deployed earlier. It records
the decision in `template-links.txt` beside the app, before it writes the registry, so that
an interruption leaves links off instead of turning them on again later. The record is the
launcher's own: it writes no preferences. It does this once
([why](../decisions.md#managed-deployment-through-a-launcher)):

- Links that the user turns off later stay off, also after updates.
- Links that are already on, or that belong to another copy or program, are left as they
  are and recorded too, so the launcher never changes them later. This includes an entry
  left by a copy that is gone: the user takes it over in Settings.
- A failed registry write is logged, does not affect the start and removes the record, so
  that the next start tries again.

The portable copy asks first. When the user selects **Website editor** and links are off
and can be turned on, Settings asks once whether to turn them on. The website opens
either way. **No** is remembered in the [preferences](preferences.md) and not asked
again. Settings does not ask in a managed copy, when another copy or program owns the
links, or when the registration cannot be read. This also applies to an installed copy
whose links the user has turned off.

On the **General** page, the **Open template links** switch turns links on and off. It acts immediately, independently of Apply/Cancel and login startup.
The page says which is the case: on, off, owned by
another copy or program, or left by a copy that is gone. The association points to the
local app, including in managed mode; opening a template does not refresh the
organization deployment.

### Another copy's registration

Turning links on or off never replaces another copy's or program's registration, with one
exception that repairs a moved folder. Turning the switch on takes an entry over when
all of this is true:

- It has exactly this app's form: the command `"<path>.exe" --template "%1"`, this app's
  description and an empty `URL Protocol` value.
- The path is on a local fixed drive that is present.
- Windows reports the file, or one of its folders, as not found.

Everything else counts as still there: network, removable and missing drives, access
denied or any other error, and a path that passes through a junction, symbolic link,
mounted volume or other reparse point (some cloud-synced folders are reparse points).
The check reads only the drive type and file attributes. It does not use the network and
never opens or runs the registered program.

Startup stays the user's choice. `/REPLACEOTHER` removes the record with the launcher's
other files. Managed uninstall removes a template handler only when its command still belongs to the
local app, and forgets the launcher's record, so that a later deployment starts afresh.

## Named local presets

The Clock page can save the current draft under a name, load a saved template
for review, or delete a saved preset. Saving a preset does not apply it to the
clock. Names contain 1–48 characters and are matched by their lowercased names;
saving an existing name replaces that preset, as the label explains. At most 50
presets are stored. Built-in format presets share the list the clock can be started from.

A saved clock holds the clock only, never the calendar.

The separate `%LOCALAPPDATA%\ElevenClock-rs\templates.json` library has a version-1
envelope containing names and validated share links. Active preferences keep their
existing schema. Reads are capped at 256 KiB; invalid/newer libraries are preserved
and preset writes are disabled rather than replacing them with an empty library.
Sharing and reviewing links remain available. Saves flush a create-new staging file
and atomically replace the library; failure preserves the in-memory library and
previous file. A killed process can leave an ignored staging file. The existing
application instance serializes normal writes; concurrent Windows sessions use
separate staging files and the last successful replacement wins. Local
presets survive app updates and removal along with other per-user data.
The retained synthetic `tests/fixtures/templates/v1-custom.json` fixture records the
version-1 persisted contract independently of the writer.

## Verification

Core tests cover link round trips, Unicode/literal text, invalid encodings, version
and field boundaries. Website tests use the same canonical link example. Portable
Settings tests verify that template staging preserves local-only settings and
changes neither active values nor storage before Apply. They also cover the list of
changes, when a theme file is written, reused or taken back, and file names made from
hostile theme names. Library tests cover
replacement, reopening, deletion, unknown-version preservation and failed commits.
Portable tests cover the registration states, the takeover rule and when Settings asks.
Launcher tests cover the one-time registration. Native registry tests use throwaway HKCU
keys to check exact ownership, takeover and cleanup.
The Settings harness checks the controls and the native template flow, including a link
with a calendar from a second instance to the written theme file.
