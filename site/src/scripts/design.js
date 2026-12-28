// The Design your clock page: one preview, and settings in three tabs.
import { setupEditor } from './editor.js';
import { setupShare } from './share.js';
import { setupThemeEditor } from './theme-editor.js';
import { createCalendar, todayNumber } from './calendar-view.js';
import { BUILT_INS, WINDOWS_COLORS, derivedColors, cssFontFamily } from './theme.js';
import { render, usesSecondZone } from './format.js';

const TABS = ['clock', 'calendar', 'colors'];

// Tabs with an address each, in the query so that a template in the fragment
// stays. Hidden panels keep what is in them.
export function setupTabs() {
  const tabs = TABS.map(name => document.getElementById(`tab-${name}`));
  function select(name, { focus = false, address = true } = {}) {
    for (const [at, tab] of tabs.entries()) {
      const chosen = TABS[at] === name;
      tab.setAttribute('aria-selected', String(chosen));
      tab.tabIndex = chosen ? 0 : -1;
      document.getElementById(`panel-${TABS[at]}`).hidden = !chosen;
      if (chosen && focus) tab.focus();
    }
    if (!address) return;
    const url = new URL(location.href);
    url.searchParams.set('tab', name);
    history.replaceState(history.state, '', url);
  }
  tabs.forEach((tab, at) => {
    tab.addEventListener('click', () => select(TABS[at]));
    tab.addEventListener('keydown', event => {
      const to = { ArrowLeft: at - 1, ArrowRight: at + 1, Home: 0, End: TABS.length - 1 }[event.key];
      if (to === undefined || event.altKey || event.ctrlKey || event.metaKey) return;
      event.preventDefault();
      select(TABS[(to + TABS.length) % TABS.length], { focus: true });
    });
  });
  const wanted = new URLSearchParams(location.search).get('tab');
  select(TABS.includes(wanted) ? wanted : 'clock', { address: false });
  return select;
}

export function setupDesign() {
  const byId = id => document.getElementById(id);
  const select = setupTabs();
  const dark = window.matchMedia('(prefers-color-scheme: dark)');

  // The clock on the taskbar keeps the last format and size that worked.
  let clock = { format: byId('format').value, font: 9 };
  const clockText = byId('preview-clock');
  function drawClock(now = new Date()) {
    clockText.textContent = render(clock.format, now);
    byId('zone-note').hidden = !usesSecondZone(clock.format);
    clockText.style.fontSize = `${clock.font}pt`;
  }

  // A light or dark taskbar to look at the design on. It follows the visitor's
  // own mode until they choose, and is no part of the design or its link.
  const taskbars = [...document.querySelectorAll('input[name="preview-taskbar"]')];
  const taskbarMode = () => taskbars.find(radio => radio.checked).value;
  function showTaskbar() {
    clockText.closest('.taskbar').dataset.theme = taskbarMode();
  }
  let chosenTaskbar = false;
  function followVisitor() {
    if (!chosenTaskbar) taskbars.find(radio => radio.value === (dark.matches ? 'dark' : 'light')).checked = true;
    showTaskbar();
  }
  followVisitor();

  const view = byId('calendar-view'), spacing = byId('calendar-spacing');
  const parts = {
    weekNumbers: byId('calendar-weeks'), todayButton: byId('calendar-today'), selectedDay: byId('calendar-selected'),
  };
  const options = () => ({
    view: view.value, spacing: spacing.value,
    ...Object.fromEntries(Object.entries(parts).map(([name, box]) => [name, box.checked])),
  });
  const calendar = createCalendar(byId('calendar'), { stage: byId('stage'), format: clock.format, options: options() });
  for (const control of [view, spacing, ...Object.values(parts)]) {
    control.addEventListener('change', () => { calendar.setOptions(options()); offer(); });
  }

  // Colors: those of the Windows mode, a built-in theme or your own.
  const source = () => document.querySelector('input[name="calendar-theme"]:checked').value;
  const ownPanel = byId('theme-own');
  let own, builtIn = 'Harbor';
  function paint() {
    const chosen = source();
    ownPanel.hidden = chosen !== 'custom';
    if (chosen === 'custom') { calendar.paint(own); return; }
    let colors;
    if (chosen === 'follow') {
      // *Follow Windows*: the mode that the preview's taskbar stands for.
      colors = WINDOWS_COLORS[taskbarMode()];
    } else {
      colors = { ...BUILT_INS[chosen], ...derivedColors(BUILT_INS[chosen]) };
    }
    calendar.paint({ colors, font: cssFontFamily() });
  }
  let themes, share, last;
  themes = setupThemeEditor({
    onLook: look => { own = look; if (source() === 'custom') calendar.paint(own); offer(); },
  });
  for (const radio of document.querySelectorAll('input[name="calendar-theme"]')) {
    radio.addEventListener('change', () => {
      if (radio.value === 'custom') themes.startFrom(builtIn);
      else if (radio.value !== 'follow') builtIn = radio.value;
      paint();
      offer();
    });
  }
  if (new URLSearchParams(location.search).get('theme') === 'custom') {
    document.querySelector('input[name="calendar-theme"][value="custom"]').checked = true;
  }
  for (const radio of taskbars) {
    radio.addEventListener('change', () => { chosenTaskbar = true; showTaskbar(); paint(); });
  }
  dark.addEventListener('change', () => { followVisitor(); paint(); });

  // What a link holds of the calendar. Its names for the parts are those it
  // hides; `undefined` while your own colors cannot be used.
  const PARTS = { today: parts.todayButton, selected: parts.selectedDay, weeks: parts.weekNumbers };
  const include = byId('include-calendar');
  function sharedCalendar() {
    const chosen = source();
    const theme = chosen === 'custom' || chosen === 'follow' ? chosen : chosen.toLowerCase();
    const custom = chosen === 'custom' ? themes.current() : undefined;
    if (chosen === 'custom' && !custom) return undefined;
    return {
      view: view.value, spacing: spacing.value,
      hide: Object.keys(PARTS).filter(part => !PARTS[part].checked),
      theme, ...(custom && { custom }),
    };
  }
  function offer() {
    if (!share) return;
    if (!last || !include.checked) { share.update(last && { clock: last }); return; }
    const chosen = sharedCalendar();
    share.update(chosen && { clock: last, calendar: chosen }, 'No link yet: correct the colors on the Colors tab.');
  }
  include.addEventListener('change', offer);
  const calendarSettings = {
    state() {
      const own = themes.state();
      return [view.value, spacing.value, ...Object.values(PARTS).map(box => box.checked), source(),
        source() === 'custom' || own.dirty ? own.fields : null];
    },
    write(shared) {
      view.value = shared.view;
      spacing.value = shared.spacing;
      for (const [part, box] of Object.entries(PARTS)) box.checked = !shared.hide.includes(part);
      const name = shared.theme === 'custom' || shared.theme === 'follow' ? shared.theme
        : Object.keys(BUILT_INS).find(builtInName => builtInName.toLowerCase() === shared.theme);
      document.querySelector(`input[name="calendar-theme"][value="${name}"]`).checked = true;
      if (shared.theme === 'custom') themes.open(shared.custom);
      else if (shared.theme !== 'follow') builtIn = name;
      include.checked = true;
      calendar.setOptions(options());
      paint();
      offer();
    },
  };

  function changed(value) {
    last = value;
    offer();
    if (!value) return;
    clock = value;
    drawClock();
    calendar.setFormat(clock.format);
  }
  const editor = setupEditor(changed);
  share = setupShare(editor, () => select('clock'), calendarSettings);
  offer();
  paint();
  share.loadHash();

  drawClock();
  setInterval(() => {
    const now = new Date();
    drawClock(now);
    calendar.setToday(todayNumber(now));
  }, 1000);
}
