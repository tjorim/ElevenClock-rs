import { setupEditor } from './editor.js';
import { DAYS, isoWeek, render } from './format.js';
(function () {
  "use strict";

  // Hero: cycle through the presets on a live clock.
  const heroClock = document.getElementById("hero-clock");
  const heroCaption = document.getElementById("hero-caption");
  const showcase = [
    ["%g%V.%u", (d) => {
      const iso = isoWeek(d);
      return `ISO week date: ${iso.year}, week ${iso.week}, ${DAYS[iso.day - 1]}`;
    }],
    ["%H:%M\n%g%V.%u", () => "Time on top, ISO week date below"],
    ["%a %d %b %H:%M:%S", () => "Weekday, date and seconds"],
    ["%y%V.%u", () => "Calendar year with ISO week"],
  ];
  let current = 0;
  let shownSince = Date.now();
  const still = window.matchMedia("(prefers-reduced-motion: reduce)").matches;

  function tick() {
    const now = new Date();
    if (!still && Date.now() - shownSince > 4000) {
      current = (current + 1) % showcase.length;
      shownSince = Date.now();
    }
    const [format, caption] = showcase[current];
    heroClock.textContent = render(format, now);
    heroCaption.textContent = caption(now);
    updatePreview(now);
  }

  // Playground.
  const input = document.getElementById("format");
  const preview = document.getElementById("preview-clock");
  function updatePreview(now) {
    const lines = input.value.split("\n").slice(0, 2);
    preview.textContent = render(lines.join("\n"), now || new Date());
    preview.style.fontSize = `${document.getElementById('template-font').value || 9}pt`;
    const theme = document.getElementById('template-theme').value;
    preview.closest('.taskbar').dataset.theme = theme;
  }
  setupEditor(updatePreview);

  tick();
  setInterval(tick, 1000);
})();
