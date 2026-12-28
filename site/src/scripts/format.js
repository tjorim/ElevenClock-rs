// A small JavaScript copy of the app's format language (crates/clock-core/FORMAT.md),
// without any DOM, used only to preview formats on this website. Token names are in
// template.js.
export const DAYS = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
export const MONTHS = ["January", "February", "March", "April", "May", "June", "July",
  "August", "September", "October", "November", "December"];
const pad = (n, digits = 2) => String(n).padStart(digits, "0");
// The directives that also accept `-`, which drops the leading zeros.
const UNPADDED = "mdjHIMSV";

export function isoWeek(date) {
  const day = date.getDay() || 7;
  const thursday = new Date(Date.UTC(date.getFullYear(), date.getMonth(), date.getDate() + 4 - day));
  const year = thursday.getUTCFullYear();
  const week = Math.ceil(((thursday - Date.UTC(year, 0, 1)) / 86400000 + 1) / 7);
  return { year, week, day };
}

function dayOfYear(date) {
  const day = Date.UTC(date.getFullYear(), date.getMonth(), date.getDate());
  return (day - Date.UTC(date.getFullYear(), 0, 1)) / 86400000 + 1;
}

// The browser does not know the zones of Windows, so the preview writes the part
// of the second zone in UTC.
const utcFields = date => ({
  getFullYear: () => date.getUTCFullYear(), getMonth: () => date.getUTCMonth(), getDate: () => date.getUTCDate(),
  getDay: () => date.getUTCDay(), getHours: () => date.getUTCHours(), getMinutes: () => date.getUTCMinutes(),
  getSeconds: () => date.getUTCSeconds(),
});

// The marks of that part, not a literal percent sign before a brace.
const MARKS = /%(%|[{}])/g;
export const usesSecondZone = format => (format.match(MARKS) ?? []).some(mark => mark !== '%%');

function tokensAt(date) {
  const iso = isoWeek(date);
  const hour12 = date.getHours() % 12 || 12;
  const tokens = {
    Y: String(date.getFullYear()), y: pad(date.getFullYear() % 100),
    G: String(iso.year), g: pad(iso.year % 100),
    m: pad(date.getMonth() + 1), d: pad(date.getDate()), j: pad(dayOfYear(date), 3),
    H: pad(date.getHours()), I: pad(hour12),
    M: pad(date.getMinutes()), S: pad(date.getSeconds()),
    p: date.getHours() < 12 ? "AM" : "PM",
    V: pad(iso.week), u: String(iso.day),
    a: DAYS[iso.day - 1].slice(0, 3), A: DAYS[iso.day - 1],
    b: MONTHS[date.getMonth()].slice(0, 3), B: MONTHS[date.getMonth()],
    "%": "%",
  };
  return tokens;
}

// `second` holds the second zone's time in its own getters; UTC unless a test
// brings the app's.
export function render(format, date, second = utcFields(date)) {
  const local = tokensAt(date);
  let tokens = local;
  // Anything the app rejects is shown as typed.
  return format.replace(/%([-_^#:0-9]*)(.?)/g, (match, modifier, token) => {
    if (!modifier && (token === '{' || token === '}')) {
      tokens = token === '{' ? tokensAt(second) : local;
      return '';
    }
    if (!(token in tokens)) return match;
    if (!modifier) return tokens[token];
    return modifier === "-" && UNPADDED.includes(token) ? String(Number(tokens[token])) : match;
  });
}

const TIME = new Set(['H', 'I', 'M', 'S', 'p']);

// The lines for a whole day picked in the calendar, as `render_day` of the app:
// those with a time are left out, and without a date it is the ISO week date.
export function renderDay(format, date) {
  // A day without a time is the same day in the second zone.
  const plain = format.replace(MARKS, (mark, what) => what === '%' ? mark : '');
  const lines = plain.replace(/\r\n/g, '\n').split('\n').map(line => {
    const tokens = (line.match(/%-?./g) ?? []).map(token => token.at(-1)).filter(token => token !== '%');
    return { line, timed: tokens.some(token => TIME.has(token)), dated: tokens.some(token => !TIME.has(token)) };
  }).filter(line => !line.timed);
  const kept = lines.some(line => line.dated) ? lines.map(line => line.line) : ['%g%V.%u'];
  return kept.map(line => render(line, date));
}
