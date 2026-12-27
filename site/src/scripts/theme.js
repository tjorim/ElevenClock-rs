// The calendar theme file rules, without any DOM. The app is the authority:
// crates/clock-core/src/theme.rs (names, colors, font and corners, which
// template.js needs too), crates/clock-windows/src/calendar/themes.rs (the file) and
// ThemeFileName in crates/clock-core/src/preferences.rs (the file name). Both are
// tested against crates/clock-windows/tests/fixtures/theme-vectors.json.

export const MAX_BYTES = 8 * 1024;
export const NAME_MAX = 48;
export const FONT_MAX = 128;
export const CORNER_RADIUS_MAX = 12;
export const READABLE = 4.5;
export const FILE_NAME_MAX = 64;
export const COLOR_FIELDS = ['background', 'text', 'muted_text', 'week_numbers', 'today', 'selected', 'border'];
const FIELDS = ['version', 'name', ...COLOR_FIELDS, 'font', 'corner_radius'];

export const BUILT_INS = Object.fromEntries([
  ['Harbor', '14213D F1F5F9 A5B4CB 7DD3C0 FFB454 34558A 3A4A6B'],
  ['Paper', 'FAF6EE 2B2620 6B6257 2F5D62 A63A1E E8D5A8 D8CFBF'],
  ['Forest', '14261C EAF4EC 9DB8A5 B9D98B F2C14E 2F5D43 365443'],
  ['Plum', '231A2E F4EEF8 B5A6C4 D9A7E0 FF9E9E 563A70 4A3A5C'],
].map(([name, colors]) => [name, Object.fromEntries(colors.split(' ').map((hex, i) => [COLOR_FIELDS[i], `#${hex}`]))]));

// The colors of *Follow Windows*, with the two that a theme does not state:
// CalendarColors::LIGHT and DARK in crates/clock-windows/src/calendar.rs.
export const WINDOWS_COLORS = Object.fromEntries(Object.entries({
  light: 'F3F3F3 1A1A1A 606060 606060 005FB8 005FB8 CCCCCC FFFFFF E5E5E5',
  dark: '202020 FFFFFF 9E9E9E A6A6A6 60CDFF 60CDFF 444444 000000 323232',
}).map(([name, colors]) => [name, Object.fromEntries(colors.split(' ')
  .map((hex, i) => [[...COLOR_FIELDS, 'selected_text', 'hover'][i], `#${hex}`]))]));

// `reason` is the app's kind of refusal; `message` says it in plain words.
export class ThemeError extends Error {
  constructor(reason, message) {
    super(message);
    this.reason = reason;
  }
}
const tooLarge = () => new ThemeError('too-large', 'The file is larger than 8 KB.');
const notJson = () => new ThemeError('not-json', 'It is not valid JSON in UTF-8.');
const fields = detail => new ThemeError('fields', detail);

// JSON.parse keeps the last of two repeated keys and forgets how a number was
// written. The app refuses the first and cares about the second, so the file is
// read here: objects stay lists of pairs and numbers stay text.
function readJson(source) {
  let at = 0;
  const take = pattern => {
    pattern.lastIndex = at;
    const found = pattern.exec(source);
    if (!found) return undefined;
    at = pattern.lastIndex;
    return found[0];
  };
  const space = () => take(/[ \t\n\r]*/y);
  const punctuation = mark => {
    space();
    if (source[at] !== mark) return false;
    at++;
    return true;
  };
  const expect = mark => { if (!punctuation(mark)) throw notJson(); };
  const string = () => {
    const token = take(/"(?:[^"\\\u0000-\u001F]|\\["\\/bfnrt]|\\u[0-9a-fA-F]{4})*"/y);
    if (token === undefined) throw notJson();
    const text = JSON.parse(token);
    // Half of a surrogate pair is not text.
    if (/\p{Cs}/u.test(text)) throw notJson();
    return text;
  };
  const value = depth => {
    if (depth > 127) throw notJson();
    space();
    if (source[at] === '"') return { type: 'string', value: string() };
    if (punctuation('{')) {
      const entries = [];
      if (!punctuation('}')) {
        do {
          space();
          const key = string();
          expect(':');
          entries.push([key, value(depth + 1)]);
        } while (punctuation(','));
        expect('}');
      }
      return { type: 'object', entries };
    }
    if (punctuation('[')) {
      const items = [];
      if (!punctuation(']')) {
        do items.push(value(depth + 1)); while (punctuation(','));
        expect(']');
      }
      return { type: 'array', items };
    }
    const number = take(/-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?/y);
    if (number !== undefined) {
      if (!Number.isFinite(Number(number))) throw notJson();
      return { type: 'number', raw: number };
    }
    if (take(/true|false|null/y) !== undefined) return { type: 'literal' };
    throw notJson();
  };
  const document = value(0);
  space();
  if (at !== source.length) throw notJson();
  return document;
}

// A whole number written without sign, fraction or exponent that fits 64 bits.
const unsigned = node => node?.type === 'number' && /^\d+$/.test(node.raw)
  && BigInt(node.raw) <= 0xFFFF_FFFF_FFFF_FFFFn ? BigInt(node.raw) : undefined;

const isName = (value, max) => value !== ''
  && !/^\p{White_Space}|\p{White_Space}$/u.test(value)
  && [...value].length <= max
  && !/[\p{Cc}\p{Cs}]/u.test(value);

// Rust's idea of white space, which is not quite that of String.prototype.trim.
export const trim = value => value.replace(/^\p{White_Space}+|\p{White_Space}+$/gu, '');
export const isColor = value => /^#[0-9A-Fa-f]{6}$/.test(value);

export function checkName(name) {
  if (!isName(name, NAME_MAX)) {
    throw new ThemeError('name', `The name must be 1 to ${NAME_MAX} characters, without spaces at either end.`);
  }
}
export function checkColor(value, field) {
  if (!isColor(value)) throw new ThemeError(`color:${field}`, `${field} is not a color like #1A2B3C.`);
}
export function checkFont(font) {
  if (!isName(font, FONT_MAX)) {
    throw new ThemeError('font', `The font must be a family name of 1 to ${FONT_MAX} characters, without spaces at either end.`);
  }
}

// Read one theme file. Returns { name, the seven colors, font?, corner_radius? }.
export function parseTheme(bytes) {
  if (bytes.length > MAX_BYTES) throw tooLarge();
  // Notepad can save UTF-8 with a byte order mark.
  if (bytes[0] === 0xEF && bytes[1] === 0xBB && bytes[2] === 0xBF) bytes = bytes.subarray(3);
  let source;
  try { source = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(bytes); }
  catch { throw notJson(); }
  const document = readJson(source);
  const newer = () => new ThemeError('version', 'Its version is not supported. This app reads version 1.');

  // The version is looked at first, so that a newer file is called that.
  if (document.type === 'array') {
    // What the app makes of a list, which it reads as fields in order.
    const first = unsigned(document.items[0]);
    if (first !== undefined && document.items.length > 1) throw notJson();
    if (first !== undefined && first !== 1n) throw newer();
  }
  if (document.type !== 'object') throw fields('The file must hold one theme: { … }.');
  const versions = document.entries.filter(([key]) => key === 'version');
  if (versions.length > 1) throw fields('The field “version” is written twice.');
  if (!versions.length) throw fields('The field “version” is missing.');
  const version = unsigned(versions[0][1]);
  if (version === undefined) throw fields('“version” must be a whole number.');
  if (version !== 1n) throw newer();

  const values = new Map();
  for (const [key, node] of document.entries) {
    // Never repeat what the file says: only the known field names are shown.
    if (!FIELDS.includes(key)) throw fields('There is a field the app does not know.');
    if (values.has(key)) throw fields(`The field “${key}” is written twice.`);
    if (key === 'corner_radius') {
      if (unsigned(node) === undefined) throw fields('“corner_radius” must be a whole number from 0 to 12.');
      values.set(key, unsigned(node));
    } else if (key === 'version') {
      values.set(key, version);
    } else {
      if (node.type !== 'string') throw fields(`“${key}” must be text in quotes.`);
      values.set(key, node.value);
    }
  }
  for (const key of ['name', ...COLOR_FIELDS]) {
    if (!values.has(key)) throw fields(`The field “${key}” is missing.`);
  }

  const theme = { name: values.get('name') };
  checkName(theme.name);
  for (const field of COLOR_FIELDS) {
    checkColor(values.get(field), field);
    theme[field] = values.get(field);
  }
  if (values.has('font')) {
    theme.font = values.get('font');
    checkFont(theme.font);
  }
  if (values.has('corner_radius')) {
    const radius = values.get('corner_radius');
    if (radius > BigInt(CORNER_RADIUS_MAX)) throw new ThemeError('corner-radius', 'corner_radius must be 0 to 12.');
    theme.corner_radius = Number(radius);
  }
  return theme;
}

// The file the editor writes, for a theme that already passed the checks.
export function themeFileText(theme) {
  const file = { version: 1, name: theme.name };
  for (const field of COLOR_FIELDS) file[field] = theme[field];
  if (theme.font !== undefined) file.font = theme.font;
  if (theme.corner_radius !== undefined) file.corner_radius = theme.corner_radius;
  return `${JSON.stringify(file, null, 2)}\n`;
}

export function isThemeFileName(name) {
  const device = name.split('.')[0].replace(/ +$/, '').replace(/[a-z]/g, c => c.toUpperCase());
  return name.length > '.json'.length
    && /\.json$/i.test(name)
    && [...name].length <= FILE_NAME_MAX
    && !name.startsWith('.')
    && !/[\p{Cc}/\\:*?"<>|]/u.test(name)
    && !/^(?:CON|PRN|AUX|NUL|CONIN\$|CONOUT\$|CLOCK\$|(?:COM|LPT)[0-9¹²³])$/.test(device);
}

// A file name the app accepts, whatever the theme is called. It is kept well
// under the limit, so that a browser can still add " (1)".
export function downloadName(name) {
  const words = name.toLowerCase().replace(/[^\p{L}\p{M}\p{N}]+/gu, '-');
  const stem = [...words].slice(0, NAME_MAX).join('').replace(/^-+|-+$/g, '') || 'theme';
  return isThemeFileName(`${stem}.json`) ? `${stem}.json` : `${stem}-theme.json`;
}

const channels = color => [1, 3, 5].map(at => parseInt(color.slice(at, at + 2), 16));
function luminance(color) {
  const [r, g, b] = channels(color).map(value => {
    const c = value / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
export function contrastRatio(a, b) {
  const la = luminance(a), lb = luminance(b);
  return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
}
// `amount` percent of the way from `from` to `to`.
function mix(from, to, amount) {
  const target = channels(to);
  return `#${channels(from).map((a, i) => Math.floor((a * (100 - amount) + target[i] * amount + 50) / 100)
    .toString(16).padStart(2, '0')).join('')}`.toUpperCase();
}

// The two colors a theme does not state, made as the app makes them.
export function derivedColors(theme) {
  const best = (surface, first, second) =>
    contrastRatio(surface, second) >= contrastRatio(surface, first) ? second : first;
  let selectedText = best(theme.selected, theme.text, theme.background);
  if (contrastRatio(theme.selected, selectedText) < READABLE) selectedText = best(theme.selected, '#000000', '#FFFFFF');
  const keepsTextReadable = fill => [theme.text, theme.muted_text, theme.today].every(color =>
    contrastRatio(theme.background, color) < READABLE || contrastRatio(fill, color) >= READABLE);
  const hover = [8, 4].map(amount => mix(theme.background, theme.text, amount)).find(keepsTextReadable)
    ?? theme.background;
  return { selected_text: selectedText.toUpperCase(), hover: hover.toUpperCase() };
}

// The kinds of text that are hard to read on the background, in the app's words.
export function hardToRead(theme) {
  return [['text', 'text'], ['muted_text', 'muted text'], ['week_numbers', 'week numbers'], ['today', 'today']]
    .filter(([field]) => contrastRatio(theme.background, theme[field]) < READABLE)
    .map(([, words]) => words);
}

// A CSS string holding one family name, followed by the calendar's own fonts.
export function cssFontFamily(font) {
  const usual = '"Segoe UI", system-ui, sans-serif';
  return font ? `"${font.replace(/["\\]/g, '\\$&')}", ${usual}` : usual;
}
