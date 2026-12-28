// Share links, the same as in the app: version 1 (clock-core::template) carries
// the clock, version 2 (clock-core::design) the calendar as well.
import { BUILT_INS, COLOR_FIELDS, CORNER_RADIUS_MAX, checkName, checkColor, checkFont } from './theme.js';

export const WEB_PREFIX = 'https://tjorim.github.io/ElevenClock-rs/#';
export const APP_PREFIX = 'elevenclock://template?';
export const TOKENS = {
  H: 'Hour (24h)', I: 'Hour (12h)', M: 'Minute', S: 'Second', p: 'AM/PM',
  Y: 'Year', y: 'Short year', G: 'ISO week-year', g: 'Short ISO year',
  V: 'ISO week', u: 'Weekday number', m: 'Month number', d: 'Day',
  j: 'Day of year', a: 'Short weekday', A: 'Weekday', b: 'Short month', B: 'Month', '%': 'Percent sign',
  '-H': 'Hour (24h), no zero', '-I': 'Hour (12h), no zero', '-M': 'Minute, no zero', '-S': 'Second, no zero',
  '-V': 'ISO week, no zero', '-m': 'Month number, no zero', '-d': 'Day, no zero', '-j': 'Day of year, no zero',
};
export const MAX_FORMAT_CHARS = 256;
export function splitFormat(format) {
  // A modified token such as %-d is one piece, but never swallows a line break.
  return format.match(/%(?:[-_^#:0-9]+.?|[\s\S])?|\n|[^%\n]+/gu) || [];
}
export function validateTemplate(value) {
  const format = value.format.replace(/\r\n/g, '\n');
  if (!format || format.split('\n').some(line => !line)) throw Error('Each line needs some content.');
  if (format.split('\n').length > 2) throw Error('Use at most two lines.');
  if ([...format].length > MAX_FORMAT_CHARS) throw Error(`Use at most ${MAX_FORMAT_CHARS} characters.`);
  if (/[\u0000-\u0009\u000B-\u001F\u007F-\u009F]/u.test(format)) throw Error('Control characters are not supported.');
  let maximum = 0;
  // Whether the open `%{` has anything in it yet; `undefined` outside a part.
  let filled, empty = true;
  for (const piece of splitFormat(format)) {
    if (piece === '%{') {
      if (filled !== undefined) throw Error('Close the part with %} before you start another with %{.');
      filled = false;
      continue;
    }
    if (piece === '%}') {
      if (filled === undefined) throw Error('There is no %{ before this %}.');
      if (!filled) throw Error('Put something between %{ and %}.');
      filled = undefined;
      continue;
    }
    if (piece === '\n') {
      if (empty) throw Error('Each line needs some content.');
      empty = true;
    } else {
      empty = false;
      if (filled !== undefined) filled = true;
    }
    if (piece.startsWith('%')) {
      if (!(piece.slice(1) in TOKENS)) throw Error(`Unsupported token: ${piece}`);
      maximum += ({ A: 9, B: 9, a: 3, b: 3, j: 3, Y: 4, G: 4, '%': 1, u: 1 })[piece.at(-1)] ?? 2;
    } else maximum += [...piece].length;
  }
  if (filled !== undefined) throw Error('A part that starts with %{ needs a %} where it ends.');
  if (empty) throw Error('Each line needs some content.');
  if (maximum > 512) throw Error('The rendered clock would be too long.');
  const font = Number(value.font);
  if (!Number.isInteger(font) || font < 6 || font > 24) throw Error('Choose a size from 6 to 24 pt.');
  return { format, font };
}
// Version 1 links need a theme. The clock always matches the taskbar now, so
// they are written with `taskbar`; older links name another one.
const THEMES = ['system', 'light', 'dark', 'taskbar'];
const encode = text => encodeURIComponent(text).replace(/[!'()*]/g, c => `%${c.charCodeAt(0).toString(16).toUpperCase()}`);
export function templateLinks(value) {
  const t = validateTemplate(value);
  const query = `1&format=${encode(t.format)}&font=${t.font}&theme=taskbar`;
  return { web: `${WEB_PREFIX}template=${query}`, app: `${APP_PREFIX}v=${query}` };
}
const MAX_LINK_BYTES = 4096;
const byteLength = text => new TextEncoder().encode(text).length;
const ENCODED = /^(?:[A-Za-z0-9_.~+\-]|%[\da-f]{2})*$/i;
const decode = raw => {
  if (!ENCODED.test(raw)) throw Error('Invalid template fields.');
  return decodeURIComponent(raw.replace(/\+/g, ' '));
};
// The part after a supported prefix, and the name of its version field.
function splitPrefix(link) {
  let query, version;
  if (link.startsWith(WEB_PREFIX)) { query = link.slice(WEB_PREFIX.length); version = 'template'; }
  else if (link.startsWith(APP_PREFIX)) { query = link.slice(APP_PREFIX.length); version = 'v'; }
  else if (link.startsWith('elevenclock://template/?')) { query = link.slice('elevenclock://template/?'.length); version = 'v'; }
  else throw Error('Use an ElevenClock template link.');
  return { query, version };
}
// Read a version 1 link; parseSharedLink reads both versions.
export function parseTemplateLink(link) {
  if (byteLength(link) > MAX_LINK_BYTES) throw Error('This template link is too long.');
  const { query, version } = splitPrefix(link);
  const values = Object.create(null);
  for (const part of query.split('&')) {
    const index = part.indexOf('=');
    if (index < 0) throw Error('Invalid template link.');
    const key = part.slice(0, index), raw = part.slice(index + 1);
    if (![version, 'format', 'font', 'theme'].includes(key) || key in values) throw Error('Invalid template fields.');
    values[key] = decode(raw);
  }
  if (values[version] !== '1' || !/^[+]?\d+$/.test(values.font ?? '') || values.format === undefined) throw Error('Invalid or unsupported template version.');
  if (!THEMES.includes(values.theme)) throw Error('Invalid or unsupported template theme.');
  return validateTemplate(values);
}

// Version 2. A design is { format, font } and, when the link carries the
// calendar, calendar: { view, spacing, hide, theme, custom }. `theme` is
// 'follow', a built-in theme's name in lower case, or 'custom'; only then there
// is `custom`, shaped like a theme file without its version.
export const VIEWS = ['month', 'continuous', 'stacked', 'side_by_side'];
export const SPACINGS = ['compact', 'comfortable', 'large'];
export const HIDEABLE = ['today', 'selected', 'weeks'];
export const CALENDAR_THEMES = ['follow', ...Object.keys(BUILT_INS).map(name => name.toLowerCase()), 'custom'];
const CUSTOM_FIELDS = ['name', ...COLOR_FIELDS, 'calendar_font', 'corner_radius'];
const V2_FIELDS = ['format', 'font', 'view', 'spacing', 'hide', 'calendar', ...CUSTOM_FIELDS];

function customFields(custom) {
  checkName(custom.name);
  const fields = [['name', encode(custom.name)]];
  for (const field of COLOR_FIELDS) {
    checkColor(custom[field], field);
    fields.push([field, encode(custom[field].toUpperCase())]);
  }
  if (custom.font !== undefined) {
    checkFont(custom.font);
    fields.push(['calendar_font', encode(custom.font)]);
  }
  const radius = custom.corner_radius;
  if (radius !== undefined) {
    if (!Number.isInteger(radius) || radius < 0 || radius > CORNER_RADIUS_MAX) throw Error('Invalid corner radius.');
    fields.push(['corner_radius', radius]);
  }
  return fields;
}
// The one way to write a design. Without a calendar it is a version 1 link.
export function sharedLinks(design) {
  const { calendar } = design;
  if (calendar === undefined) return templateLinks(design);
  const { format, font } = validateTemplate(design);
  const { view, spacing, hide, theme } = calendar;
  if (!VIEWS.includes(view) || !SPACINGS.includes(spacing) || !CALENDAR_THEMES.includes(theme)
    || !hide.every(part => HIDEABLE.includes(part))) throw Error('Invalid calendar.');
  const fields = [
    ['format', encode(format)], ['font', font], ['view', view], ['spacing', spacing],
    ['hide', HIDEABLE.filter(part => hide.includes(part)).join(',')], ['calendar', theme],
    ...(theme === 'custom' ? customFields(calendar.custom) : []),
  ];
  const query = ['2', ...fields.map(([key, value]) => `${key}=${value}`)].join('&');
  const links = { web: `${WEB_PREFIX}template=${query}`, app: `${APP_PREFIX}v=${query}` };
  // The web form is the longer of the two.
  if (byteLength(links.web) > MAX_LINK_BYTES) throw Error('This design is too long for a share link.');
  return links;
}

// A whole number of one or two digits, without sign or leading zero.
function wholeNumber(raw) {
  if (!/^(?:0|[1-9]\d?)$/.test(raw)) throw Error('Invalid number.');
  return Number(raw);
}
function readVersion2(query, version) {
  const fields = new Map();
  for (const part of query.split('&')) {
    const index = part.indexOf('=');
    const key = part.slice(0, index);
    if (index < 0 || (key !== version && !V2_FIELDS.includes(key)) || fields.has(key)) throw Error('Invalid fields.');
    fields.set(key, part.slice(index + 1));
  }
  // Whatever is left at the end does not belong in this link.
  const take = key => {
    if (!fields.has(key)) throw Error('Missing field.');
    const raw = fields.get(key);
    fields.delete(key);
    return raw;
  };
  take(version);
  const format = decode(take('format'));
  const font = wholeNumber(take('font'));
  // Names from fixed lists are read as written, without percent encoding.
  const view = take('view'), spacing = take('spacing'), hidden = take('hide'), theme = take('calendar');
  const hide = hidden === '' ? [] : hidden.split(',');
  // Each part at most once, in the order of HIDEABLE.
  if (HIDEABLE.filter(part => hide.includes(part)).join(',') !== hidden) throw Error('Invalid parts.');
  const calendar = { view, spacing, hide, theme };
  if (theme === 'custom') {
    const custom = calendar.custom = { name: decode(take('name')) };
    for (const field of COLOR_FIELDS) custom[field] = decode(take(field));
    if (fields.has('calendar_font')) custom.font = decode(take('calendar_font'));
    if (fields.has('corner_radius')) custom.corner_radius = wholeNumber(take('corner_radius'));
    // Checked first: capitals can make hex digits of other letters.
    for (const field of COLOR_FIELDS) {
      checkColor(custom[field], field);
      custom[field] = custom[field].toUpperCase();
    }
  }
  if (fields.size) throw Error('Unexpected fields.');
  const design = { ...validateTemplate({ format, font }), calendar };
  // Writing it checks the lists, the theme's rules and the length.
  sharedLinks(design);
  return design;
}
// Read a version 1 or version 2 link.
export function parseSharedLink(link) {
  if (byteLength(link) > MAX_LINK_BYTES) throw Error('This template link is too long.');
  const { query, version } = splitPrefix(link);
  // One message for everything: it must not repeat what the link says.
  try {
    return query.split('&').includes(`${version}=2`) ? readVersion2(query, version) : parseTemplateLink(link);
  } catch { throw Error('Invalid template link.'); }
}

// A shared link may replace only an unchanged draft or one the user agrees to
// discard. Validate before prompting or touching the current controls. `read`
// gives { format, font } and, where the page has one, the state of its
// `calendar`, which only a link with a calendar replaces.
export function createTemplateLoader(read, apply, confirm) {
  const clockOf = ({ format, font }) => JSON.stringify({ format, font });
  const calendarOf = value => JSON.stringify(value.calendar ?? null);
  let clock = clockOf(read()), calendar = calendarOf(read());
  return link => {
    const template = parseSharedLink(link);
    const now = read();
    const edited = clockOf(now) !== clock || (template.calendar && calendarOf(now) !== calendar);
    if (edited && !confirm()) return false;
    apply(template);
    clock = clockOf(read());
    if (template.calendar) calendar = calendarOf(read());
    return true;
  };
}

const MARKS = { '%{': 'Second time zone starts %{', '%}': 'Second time zone ends %}' };
// What the editor writes on the chip of one piece.
export function describePiece(piece) {
  if (piece === '\n') return 'New line';
  if (MARKS[piece]) return MARKS[piece];
  return piece.startsWith('%') ? `${TOKENS[piece.slice(1)] ?? 'Token'} ${piece}` : `Text: ${piece}`;
}
