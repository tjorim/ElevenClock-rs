import test from 'node:test';
import assert from 'node:assert/strict';
import {
  validateTemplate, templateLinks, parseTemplateLink, splitFormat, createTemplateLoader,
  sharedLinks, parseSharedLink, VIEWS, SPACINGS, HIDEABLE, CALENDAR_THEMES,
} from '../site/src/scripts/template.js';
import { COLOR_FIELDS } from '../site/src/scripts/theme.js';
import { designLinks } from '../site/src/scripts/share.js';
import { readFile } from 'node:fs/promises';

// clock-core's design tests read the same file.
const designs = JSON.parse(await readFile(new URL('../crates/clock-core/tests/fixtures/share-link-vectors.json', import.meta.url), 'utf8'));
const WEB = 'https://tjorim.github.io/ElevenClock-rs/#';
test('template codec matches the app contract and retains literal Unicode text', () => {
  const value = { format: '%H:%M\né & 日 %%', font: 12 };
  const links = templateLinks(value);
  for (const link of Object.values(links)) assert.deepEqual(parseTemplateLink(link), value);
  assert.equal(templateLinks({format:'%H:%M',font:9}).app,
    'elevenclock://template?v=1&format=%25H%3A%25M&font=9&theme=taskbar');
  assert.equal(splitFormat(value.format).join(''), value.format);
});
test('links reject unsupported data, extra fields, duplicate fields and malformed encoding', () => {
  const valid = templateLinks({format:'%H',font:9}).app;
  assert.deepEqual(parseTemplateLink(valid.replace('template?', 'template/?')), parseTemplateLink(valid));
  for (const link of [valid.replace('v=1','v=2'),valid+'&startup=true',valid+'&font=10',
    valid.replaceAll('%25H','%FF'),valid.replaceAll('%25H','%00'),valid.replaceAll('%25H','%2'),
    valid.replace('font=9','font=25'),valid+'#extra']) assert.throws(() => parseTemplateLink(link));
  for (const format of ['', '%Q', '%', '%H\n\n%M', '%H\n%M\n%S', '%B'.repeat(128), 'x'.repeat(257), '%H\t%M']) assert.throws(() => validateTemplate({format,font:9}));
});
test('malformed UTF-8 rejects repeated and mixed encodings without recursive decoding', () => {
  const link = format => `elevenclock://template?v=1&format=${format}&font=9&theme=dark`;
  for (const format of ['%FF%FF', '%25H%00%25M', '%25H%ff%25M', '%C0%80', '%ED%A0%80', '%GG']) {
    assert.throws(() => parseTemplateLink(link(format)));
  }
  assert.deepEqual(parseTemplateLink(link('%25%25FF%20%2B%20%26%20%3D')),
    { format: '%%FF + & =', font: 9 });
});
test('incoming links preserve dirty edits unless confirmed and reset the baseline after loading', () => {
  let draft = { format: '%H', font: 9 };
  let allow = false, prompts = 0, writes = 0;
  const load = createTemplateLoader(() => draft, template => { draft = template; writes++; },
    () => { prompts++; return allow; });
  const incoming = templateLinks({ format: '%M', font: 12 }).web;
  draft.font = 10;
  assert.equal(load(incoming), false);
  assert.deepEqual(draft, { format: '%H', font: 10 });
  assert.equal(writes, 0);
  allow = true;
  assert.equal(load(incoming), true);
  assert.deepEqual(draft, { format: '%M', font: 12 });
  assert.equal(prompts, 2);
  assert.equal(load(incoming), true);
  assert.equal(prompts, 2);
  draft.format = 'my unsaved text';
  assert.throws(() => load(incoming + '&startup=true'));
  assert.equal(draft.format, 'my unsaved text');
  assert.equal(writes, 2);
});
test('website and app share one template contract (crates/clock-core/tests/fixtures/template-vectors.json)', async () => {
  const { readFile } = await import('node:fs/promises');
  const vectors = JSON.parse(await readFile(new URL('../crates/clock-core/tests/fixtures/template-vectors.json', import.meta.url), 'utf8'));
  // Every theme loads; a link is written with `taskbar`.
  for (const { link, written = link, format, font } of vectors.accept) {
    assert.deepEqual(parseTemplateLink(link), { format, font });
    assert.equal(templateLinks({ format, font }).app, written);
  }
  for (const link of vectors.reject) assert.throws(() => parseTemplateLink(link));
});

test('website and app agree on version 2 links', () => {
  for (const { about, link, written = link, design } of designs.accept) {
    const web = written.replace('elevenclock://template?v=', `${WEB}template=`);
    assert.deepEqual(parseSharedLink(link), design, about);
    assert.deepEqual(sharedLinks(design), { web, app: written }, about);
    assert.deepEqual(parseSharedLink(web), design, about);
  }
  for (const { about, link } of designs.reject) {
    assert.throws(() => parseSharedLink(link), error => {
      // Fixed words, whatever the link says.
      assert.match(error.message, /^(Invalid template link|This template link is too long|Use an ElevenClock template link)\.$/, about);
      return true;
    }, about);
  }
});

test('the design page offers the calendar only when it is given', () => {
  for (const { about, design } of designs.accept) {
    const { calendar, ...clock } = design;
    assert.deepEqual(designLinks({ clock, calendar }), sharedLinks(design), about);
    assert.match(designLinks({ clock }).web, /#template=1&/, about);
  }
});

test('a link with a calendar asks before replacing calendar edits, a version 1 link does not', () => {
  let draft = { format: '%H', font: 9, calendar: 'as started' }, prompts = 0;
  const load = createTemplateLoader(() => draft,
    template => { draft = { ...draft, format: template.format, calendar: template.calendar?.view ?? draft.calendar }; },
    () => { prompts++; return false; });
  draft.calendar = 'edited';
  const clock = { format: '%H', font: 9 };
  assert.equal(load(sharedLinks(clock).web), true);
  const calendar = { view: 'stacked', spacing: 'compact', hide: [], theme: 'plum' };
  assert.equal(load(sharedLinks({ ...clock, calendar }).web), false);
  assert.equal(prompts, 1);
});

test('without a calendar a design is a version 1 link', () => {
  const clock = { format: '%H:%M', font: 12 };
  assert.deepEqual(sharedLinks(clock), templateLinks(clock));
  assert.deepEqual(parseSharedLink(sharedLinks(clock).web), clock);
});

test('the writer refuses what no link can hold', () => {
  const colors = Object.fromEntries(COLOR_FIELDS.map(field => [field, '#000000']));
  const calendar = { view: 'month', spacing: 'comfortable', hide: [], theme: 'custom', custom: { name: 'a', ...colors } };
  const write = change => () => sharedLinks({ format: '%H', font: 9, calendar: { ...calendar, ...change } });
  write({})();
  for (const change of [{ view: 'week' }, { spacing: 'cosy' }, { hide: ['clock'] }, { theme: 'Harbor' },
    { custom: { ...calendar.custom, name: ' a' } }, { custom: { ...calendar.custom, text: 'red' } },
    { custom: { ...calendar.custom, corner_radius: 13 } }]) assert.throws(write(change), JSON.stringify(change));
  const long = '\u{1F550}';
  assert.throws(() => sharedLinks({ format: long.repeat(256), font: 9, calendar: { ...calendar,
    custom: { name: long.repeat(48), ...colors, font: long.repeat(128) } } }), /too long/);
});

test('generated designs survive both link forms', () => {
  // A fixed seed, so that a failure happens again.
  let state = 284;
  const random = below => {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    return Math.floor(state / 2 ** 32 * below);
  };
  const pick = list => list[random(list.length)];
  const some = (list, length) => Array.from({ length }, () => pick(list)).join('');
  const text = [...'aZ09 &=#%+?/\\<>"\'.,~é日\u{1F550}\u00A0\uFEFF'];
  const name = longest => `n${some(text, random(longest - 2))}n`;
  const color = () => `#${some([...'0123456789ABCDEF'], 6)}`;
  for (let round = 0; round < 500; round++) {
    const design = {
      format: some(['%H', '%M', '%-d', '%B', '%%', ' ', ':', '&', '=', '#', '+', 'é', '日'], 1 + random(20))
        + pick(['', '\n%a', '\nx']),
      font: 6 + random(19),
    };
    if (random(4)) {
      const theme = pick(CALENDAR_THEMES);
      design.calendar = {
        view: pick(VIEWS), spacing: pick(SPACINGS), hide: HIDEABLE.filter(() => random(2)), theme,
      };
      if (theme === 'custom') {
        design.calendar.custom = { name: name(48), ...Object.fromEntries(COLOR_FIELDS.map(field => [field, color()])) };
        if (random(2)) design.calendar.custom.font = name(64);
        if (random(2)) design.calendar.custom.corner_radius = random(13);
      }
    }
    for (const link of Object.values(sharedLinks(design))) assert.deepEqual(parseSharedLink(link), design, link);
  }
});
