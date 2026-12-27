// A small JavaScript copy of the app's format language (crates/clock-core/FORMAT.md),
// used only to preview formats on the website. Token names are in template.js.
export const DAYS = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const MONTHS = ["January", "February", "March", "April", "May", "June", "July",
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

export function render(format, date) {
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
  // Anything the app rejects is shown as typed.
  return format.replace(/%([-_^#:0-9]*)(.?)/g, (match, modifier, token) => {
    if (!(token in tokens)) return match;
    if (!modifier) return tokens[token];
    return modifier === "-" && UNPADDED.includes(token) ? String(Number(tokens[token])) : match;
  });
}
