// The home page: the clock in the hero, the small "Try a format" box, and the
// way on to the design page.
import { render, usesSecondZone, isoWeek, DAYS } from './format.js';
import { WEB_PREFIX, parseSharedLink, validateTemplate } from './template.js';
import { FORMAT_HASH } from './share.js';

// Template links name the home page: the app makes them and they were shared.
// A usable one goes on to the design page, without an entry in the history that
// would lead back here.
export function forwardTemplate(design, go = url => location.replace(url)) {
  if (!location.hash.startsWith('#template=')) return true;
  try { parseSharedLink(WEB_PREFIX + location.hash.slice(1)); }
  catch { return false; }
  go(design + location.hash);
  return true;
}

export function setupHome() {
  const heroClock = document.getElementById('hero-clock');
  const heroCaption = document.getElementById('hero-caption');
  const input = document.getElementById('format');
  const preview = document.getElementById('preview-clock');
  const link = document.getElementById('design-link');
  const error = document.getElementById('try-error');
  const zoneNote = document.getElementById('try-zone-note');
  const design = link.getAttribute('href');
  const forward = () => {
    if (!forwardTemplate(design)) error.textContent = 'This template link cannot be used. Ask for a new one, or design your clock here.';
  };

  // The box keeps showing the last format that could be used, by the rules of
  // a template.
  let format = '';
  function read() {
    const value = input.value;
    input.rows = Math.min(Math.max(value.split('\n').length, 2), 8);
    try {
      validateTemplate({ format: value, font: 9 });
      format = value;
      error.textContent = '';
      input.removeAttribute('aria-invalid');
    } catch (failure) {
      error.textContent = failure.message;
      input.setAttribute('aria-invalid', 'true');
    }
    link.setAttribute('href', value ? `${design}${FORMAT_HASH}${encodeURIComponent(value.toWellFormed?.() ?? value)}` : design);
    preview.textContent = render(format, new Date());
    zoneNote.hidden = !usesSecondZone(format);
  }
  input.addEventListener('input', read);

  // Hero: cycle through the presets on a live clock.
  const showcase = [
    ['%g%V.%u', date => {
      const iso = isoWeek(date);
      return `ISO week date: ${iso.year}, week ${iso.week}, ${DAYS[iso.day - 1]}`;
    }],
    ['%H:%M\n%g%V.%u', () => 'Time on top, ISO week date below'],
    ['%a %d %b %H:%M:%S', () => 'Weekday, date and seconds'],
    ['%y%V.%u', () => 'Calendar year with ISO week'],
  ];
  let current = 0, shownSince = Date.now();
  const still = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  function tick() {
    const now = new Date();
    if (!still && Date.now() - shownSince > 4000) {
      current = (current + 1) % showcase.length;
      shownSince = Date.now();
    }
    const [shown, caption] = showcase[current];
    heroClock.textContent = render(shown, now);
    heroCaption.textContent = caption(now);
    preview.textContent = render(format, now);
  }

  read();
  tick();
  setInterval(tick, 1000);
  window.addEventListener('hashchange', forward);
  forward();
}
