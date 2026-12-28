import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createWheel } from '../site/src/scripts/calendar-view.js';
import { templateLinks } from '../site/src/scripts/template.js';
import { runInBrowser, siteScript } from './headless-browser.mjs';

test('one notch of the wheel is one month, and so is a swipe on a touchpad', () => {
  const turn = createWheel();
  let now = 0;
  const pixels = (deltaY, extra) => turn({ deltaY, deltaMode: 0, timeStamp: now, ...extra });
  // A mouse, whatever size the browser gives a notch.
  assert.deepEqual([100, -100, 53, 150, 400].map(delta => pixels(delta)), [1, -1, 1, 1, 4]);
  assert.equal(turn({ deltaY: 3, deltaMode: 1, timeStamp: now }), 1);
  // A touchpad: however far a swipe coasts, and again for the next one.
  const swipe = (sign, first = 4) => [first, 18, 45, 90, 120, 110, 80, 60, 45, 33, 25, 18, 13, 9, 6, 4, 2, 1]
    .reduce((months, part) => {
      now += 16;
      return months + pixels(sign * part, { wheelDeltaY: -3 * sign * part });
    }, 0);
  now = 1000;
  assert.deepEqual([swipe(1), swipe(1), swipe(-1), swipe(-1, 70)], [1, 1, -1, -1]);
  // A touch moves nothing.
  now = 5000;
  assert.deepEqual([5, 10, 5].map(delta => pixels(delta)), [0, 0, 0]);
});

// The result of checks that run in the page.
const checks = (imports, markup, body) => `${markup}<output id="result" data-status="pending"></output>
  <script type="module">
    ${imports}
    const result = document.getElementById('result');
    const check = (actual, expected, label) => {
      if (JSON.stringify(actual) !== JSON.stringify(expected)) throw Error(label + ': ' + JSON.stringify(actual) + ' instead of ' + JSON.stringify(expected));
    };
    try {
      ${body}
      result.dataset.status = 'passed';
    } catch (error) { result.dataset.status = 'failed'; result.textContent = error.stack; }
  </script>`;
const passes = (t, html) => {
  const output = runInBrowser(t, html);
  if (output !== undefined) assert.match(output, /<output id="result" data-status="passed">/, output.slice(output.indexOf('<output')));
};

test('the calendar is used with keyboard, pointer and wheel, and names its days as the app does', { timeout: 80_000 }, (t) => {
  passes(t, checks(
    `import { createCalendar } from ${siteScript('calendar-view.js')};
     import { dayNumber } from ${siteScript('calendar-dates.js')};`,
    '<div id="calendar"></div><button id="elsewhere">elsewhere</button>',
    `
    const root = document.getElementById('calendar');
    const calendar = createCalendar(root, { today: dayNumber(2026, 11, 27), format: '%H:%M\\n%g%V.%u' });
    const one = selector => root.querySelector(selector);
    const all = selector => [...root.querySelectorAll(selector)];
    const titles = () => all('.cal-title:not([hidden])').map(title => title.textContent);
    const selected = () => one('button[tabindex="0"]').getAttribute('aria-label');
    const press = (key, extra = {}) => document.activeElement.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...extra }));
    const wheel = (element, deltaY, extra = {}) => {
      const event = new WheelEvent('wheel', { deltaY, bubbles: true, cancelable: true, ...extra });
      element.dispatchEvent(event);
      return event.defaultPrevented;
    };

    check(titles(), ['December 2026'], 'title');
    check(selected(), 'Sunday 27 December 2026, week 52, today', 'the day at opening');
    check(all('button[tabindex="0"]').length, 1, 'one tab stop in the grid');
    check(all('button[data-day]').length, 42, 'days of one month');
    check(one('[role=grid]').getAttribute('aria-label'), 'December 2026', 'grid name');
    check(all('[role=rowheader]').map(header => header.getAttribute('aria-label'))[0], 'Week 49', 'week name');
    check([...root.querySelectorAll('button')].filter(button => button.tabIndex >= 0 && !button.hidden)
      .map(button => button.getAttribute('aria-label') ?? button.textContent),
      ['Previous month', 'Next month', selected(), 'Today', 'Copy'], 'tab order');
    check(one('.cal-value').textContent, '2652.7', 'the day in the clock format, without the time');

    one('button[tabindex="0"]').focus();
    press('ArrowRight');
    check(selected(), 'Monday 28 December 2026, week 53', 'right');
    check(document.activeElement.getAttribute('aria-label'), selected(), 'the focus follows');
    press('ArrowDown');
    check(titles(), ['January 2027'], 'down into another month');
    press('End');
    check(selected(), 'Sunday 10 January 2027, week 1', 'end of the week');
    press('Home');
    press('PageDown');
    check(selected(), 'Thursday 4 February 2027, week 5', 'page down');
    press('PageUp', { shiftKey: true });
    check(titles(), ['February 2026'], 'a year back');
    press('t');
    check(selected(), 'Sunday 27 December 2026, week 52, today', 'T');

    one('[aria-label="Next month"]').focus();
    one('[aria-label="Next month"]').click();
    check([titles()[0], document.activeElement.getAttribute('aria-label')], ['January 2027', 'Next month'], 'a button keeps the focus');
    check(all('[role=status]').map(status => status.textContent).includes('January 2027'), true, 'and says the month');
    const chosen = () => all('.cal-selected, .cal-chosen').map(day => day.getAttribute('aria-label'));
    check([chosen(), one('.cal-value').textContent], [[], '2652.7'], 'another month has no selected day');
    press('ArrowRight');
    check([chosen().length, one('.cal-value').textContent], [0, '2652.7'], 'arrows belong to the grid');
    one('[aria-label="Previous month"]').click();
    one('[aria-label="Previous month"]').click();
    check([titles()[0], chosen().length], ['November 2026', 0], 'nor has the month before');
    one('[aria-label="Next month"]').click();
    check(chosen(), ['Sunday 27 December 2026, week 52, today'], 'back in its month it is selected');
    one('[aria-label="Next month"]').click();
    one('button[tabindex="0"]').focus();
    check(selected(), 'Wednesday 27 January 2027, week 4', 'the keyboard is on the same day');
    press('ArrowRight');
    check(chosen(), ['Thursday 28 January 2027, week 4'], 'and goes on from there');
    one('.cal-today-button').click();
    check(titles(), ['December 2026'], 'Today');
    all('button[data-day]').find(day => day.getAttribute('aria-label').startsWith('Friday 1 January')).click();
    check([titles()[0], one('.cal-value').textContent], ['January 2027', '2653.5'], 'a click on a dimmed day');
    check(document.activeElement.getAttribute('aria-label'), selected(), 'takes the keyboard');

    check(wheel(one('.cal-title'), 100), true, 'the wheel over the calendar is taken');
    check(titles(), ['February 2027'], 'one notch');
    wheel(one('.cal-title'), -100);
    check(wheel(one('.cal-title'), 100, { ctrlKey: true }), false, 'zooming is not');
    // A scroll of the page that passes over the calendar stays with the page.
    await new Promise(done => setTimeout(done, 400));
    wheel(document.getElementById('elsewhere'), 100);
    check([wheel(one('.cal-title'), 100), titles()[0]], [false, 'January 2027'], 'passing over');

    calendar.setOptions({ view: 'side_by_side' });
    check(titles(), ['December 2026', 'January 2027', 'February 2027'], 'three months');
    check(all('[role=grid]').map(grid => grid.getAttribute('aria-label')), titles(), 'each with its grid');
    check(all('button[data-day]').length, 31 + 31 + 28, 'each day once');
    check(all('button[tabindex="0"]').length, 1, 'one tab stop in all');
    calendar.setOptions({ view: 'stacked' });
    check(all('[role=grid]').length, 3, 'stacked');
    calendar.setOptions({ view: 'continuous' });
    check([all('button[data-day]').length, all('.cal-span').length], [70, 3], 'ten weeks and their months');
    check(one('[aria-label="Previous month"]') !== null && root.classList.contains('cal-tall'), true, 'arrows turn');

    calendar.setOptions({ view: 'month', weekNumbers: false, todayButton: false, selectedDay: false });
    check(all('[role=rowheader]').length, 0, 'no week numbers');
    check(selected().includes('week'), false, 'nor in the names');
    check([one('.cal-today-button').hidden, one('.cal-copy').hidden, one('.cal-value').hidden], [true, true, true], 'hidden parts');

    calendar.setOptions({ todayButton: true, selectedDay: true });
    Object.defineProperty(navigator, 'clipboard', { value: { writeText: async text => { window.copied = text; } } });
    one('.cal-copy').click();
    await new Promise(done => setTimeout(done, 10));
    check([window.copied, one('.cal-copy').textContent], ['2653.5', 'Copied'], 'copy');
    calendar.setFormat('%A\\n%d %B');
    check([one('.cal-copy').textContent, [...one('.cal-value').children].map(line => line.textContent)],
      ['Copy', ['Friday', '01 January']], 'another format');
    calendar.setToday(dayNumber(2026, 11, 28));
    check(selected(), 'Friday 1 January 2027', 'another today leaves another selection');

    const edge = createCalendar(root, { today: dayNumber(9998, 11, 31), format: '%d' });
    check(all('button[data-day]:disabled').length > 0, true, 'days past the range cannot be chosen');
    `));
});

test('tabs have addresses, and a usable template link on the home page goes on to the design page', { timeout: 80_000 }, (t) => {
  const link = new URL(templateLinks({ format: '%H', font: 9 }).web).hash;
  passes(t, checks(
    `import { setupTabs } from ${siteScript('design.js')};
     import { forwardTemplate } from ${siteScript('home.js')};`,
    ['clock', 'calendar', 'colors'].map(name => `<button role="tab" id="tab-${name}">${name}</button>
      <div id="panel-${name}"><input id="field-${name}"></div>`).join(''),
    `
    const hidden = () => ['clock', 'calendar', 'colors'].map(name => document.getElementById('panel-' + name).hidden);
    location.hash = 'kept';
    const select = setupTabs();
    check(hidden(), [false, true, true], 'the first tab');
    document.getElementById('field-clock').value = 'unsaved';
    const tab = document.getElementById('tab-clock');
    tab.focus();
    const press = key => document.activeElement.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }));
    press('ArrowLeft');
    check([hidden(), document.activeElement.id], [[true, true, false], 'tab-colors'], 'arrows wrap around');
    check([location.search, location.hash], ['?tab=colors', '#kept'], 'the address, keeping the fragment');
    press('Home');
    check(document.getElementById('field-clock').value, 'unsaved', 'hidden panels keep their fields');
    select('calendar');
    check(['clock', 'calendar', 'colors'].map(name => document.getElementById('tab-' + name).tabIndex), [-1, 0, -1], 'one tab stop');

    const gone = [];
    const forward = hash => { location.hash = hash; return forwardTemplate('design/', url => gone.push(url)); };
    check(forward(${JSON.stringify(link)}), true, 'a usable link');
    check(gone, ['design/' + ${JSON.stringify(link)}], 'goes on with its fragment');
    check(forward('#template=2&format=x'), false, 'an unusable one is reported');
    check(forward('#try'), true, 'another anchor');
    check(gone.length, 1, 'stays');
    `));
});

// Released copies of the app cannot be changed, and 0.5.0 opens these two
// addresses on the front page: `/#try` from Website editor, and `/#template=…`
// from a shared clock. They must keep working.
test('the addresses that app version 0.5.0 opens keep working', { timeout: 80_000 }, (t) => {
  assert.match(readFileSync('site/src/pages/index.astro', 'utf8'), /<section id="try"/);
  // The link as 0.5.0 writes it, not one made by the current website.
  const link = '#template=1&format=%25H%3A%25M&font=9&theme=taskbar';
  passes(t, checks(`import { forwardTemplate } from ${siteScript('home.js')};`, '', `
    const gone = [];
    location.hash = ${JSON.stringify(link)};
    check(forwardTemplate('design/', url => gone.push(url)), true, 'the template link');
    check(gone, ['design/' + ${JSON.stringify(link)}], 'goes on to the design page with it');
    location.hash = '#try';
    check([forwardTemplate('design/', url => gone.push(url)), gone.length], [true, 1], '#try stays');
  `));
});

test('the pages have the elements the scripts look for', () => {
  for (const [page, scripts] of [['design.astro', ['design.js', 'editor.js', 'share.js']], ['index.astro', ['home.js']]]) {
    const markup = readFileSync(`site/src/pages/${page}`, 'utf8');
    for (const script of scripts) {
      for (const [, id] of readFileSync(`site/src/scripts/${script}`, 'utf8').matchAll(/(?:byId|getElementById)\('([\w-]+)'\)/g)) {
        assert.ok(markup.includes(`id="${id}"`), `${page} has no #${id}, which ${script} uses`);
      }
    }
  }
});
