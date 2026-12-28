import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { render, renderDay, usesSecondZone } from '../site/src/scripts/format.js';
import { TOKENS, describePiece, splitFormat, validateTemplate } from '../site/src/scripts/template.js';

const vectors = JSON.parse(await readFile(new URL('../crates/clock-core/tests/fixtures/format-vectors.json', import.meta.url), 'utf8'));
const validate = format => validateTemplate({ format, font: 9 });

test('website and app support the same tokens (crates/clock-core/tests/fixtures/format-vectors.json)', () => {
  assert.deepEqual(Object.keys(TOKENS).sort(), [...vectors.tokens].sort());
  for (const token of vectors.tokens) assert.doesNotThrow(() => validate(`%${token}`), token);
});
test('website preview renders like the app', () => {
  for (const { format, at, lines } of vectors.render) {
    // `at` has no offset, so both sides read it as local civil time.
    assert.deepEqual(render(format, new Date(at)).split('\n'), lines, `${format} ${at}`);
    assert.doesNotThrow(() => validate(format), format);
  }
});
test('website reads a part of the second zone like the app', () => {
  for (const { format, at, second, lines } of vectors.second_zone) {
    // Both as local civil time, which the offsets of the vectors stand for.
    const civil = text => new Date(text.slice(0, 19));
    assert.deepEqual(render(format, civil(at), civil(second)).split('\n'), lines, format);
    assert.doesNotThrow(() => validate(format), format);
    assert.ok(usesSecondZone(format), format);
  }
});
test('the preview writes the part of the second zone in UTC', () => {
  const now = new Date(Date.UTC(2026, 4, 4, 13, 45));
  assert.equal(render('%{%Y-%m-%d %H:%M %a%}', now), '2026-05-04 13:45 Mon');
  assert.equal(usesSecondZone('%H:%M %%{'), false);
  assert.equal(render('%%{ %H', new Date('2026-05-04T10:00:00')), '%{ 10');
  assert.deepEqual(renderDay('%{%H:%M%}\n%d %{%b%}', new Date('2026-05-04T12:00:00')), ['04 May']);
});
test('website rejects what the app rejects and keeps each token in one piece', () => {
  for (const format of vectors.reject) {
    assert.throws(() => validate(format), format);
    assert.equal(splitFormat(format).join(''), format);
  }
  assert.deepEqual(splitFormat('%-d/%_H %-\n%😀'), ['%-d', '/', '%_H', ' ', '%-', '\n', '%😀']);
  assert.equal(render('%-A %-% %--d', new Date('2026-05-04T10:00:00')), '%-A %-% %--d');
});
test('the picked day leaves out the lines with a time, also without leading zeros', () => {
  const day = new Date('2026-05-04T12:00:00');
  assert.deepEqual(renderDay('%-H:%M\n%-d %B, %j', day), ['4 May, 124']);
  assert.deepEqual(renderDay('%-H:%-M', day), ['2619.1']);
});
test('the editor names each piece of a format', () => {
  assert.deepEqual(splitFormat('%H / %{%M%}\n').map(describePiece),
    [`${TOKENS.H} %H`, 'Text:  / ', 'Second time zone starts %{', `${TOKENS.M} %M`, 'Second time zone ends %}', 'New line']);
});
