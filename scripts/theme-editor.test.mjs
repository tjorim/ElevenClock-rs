import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import {
  BUILT_INS, parseTheme, themeFileText, downloadName, isThemeFileName, derivedColors, hardToRead,
  cssFontFamily, trim,
} from '../site/src/scripts/theme.js';

// crates/clock-windows/src/calendar/themes/tests.rs reads the same file.
const vectors = JSON.parse(await readFile(new URL('../crates/clock-windows/tests/fixtures/theme-vectors.json', import.meta.url), 'utf8'));

function bytes({ file, hex, pad_to: length }) {
  const content = hex === undefined ? Buffer.from(file, 'utf8') : Buffer.from(hex, 'hex');
  return new Uint8Array(length ? Buffer.concat([content, Buffer.alloc(length - content.length, ' ')]) : content);
}

test('website and app read the same theme files', () => {
  for (const { about, theme, ...example } of vectors.valid) assert.deepEqual(parseTheme(bytes(example)), theme, about);
  for (const { about, reason, ...example } of vectors.invalid) {
    assert.throws(() => parseTheme(bytes(example)), error => {
      assert.equal(error.reason, reason, about);
      // Plain words, which repeat nothing from the file.
      assert.match(error.message, /\.$|…|\{ … \}/, about);
      return true;
    }, about);
  }
});

test('a refusal never repeats what the file says', () => {
  const file = JSON.stringify({ version: 1, '<img src=x>': '<secret>' });
  assert.throws(() => parseTheme(new TextEncoder().encode(file)), error => !/img|secret/.test(error.message));
});

test('a deeply nested file is refused without running out of stack', () => {
  assert.throws(() => parseTheme(new TextEncoder().encode('['.repeat(8000))), { reason: 'not-json' });
});

test('the website writes files the app accepts', () => {
  for (const { about, theme, file } of vectors.written) {
    assert.equal(themeFileText(theme), file, about);
    assert.deepEqual(parseTheme(new TextEncoder().encode(file)), theme, about);
  }
});

test('derived colors, contrast warnings and built-in themes are the app’s', () => {
  for (const { about, colors, hard_to_read: hard, ...derived } of vectors.derived) {
    assert.deepEqual(derivedColors(colors), derived, about);
    assert.deepEqual(hardToRead(colors), hard, about);
  }
  assert.deepEqual(Object.keys(BUILT_INS), vectors.built_in.map(theme => theme.name));
  for (const { name, colors, hard_to_read: hard, ...derived } of vectors.built_in) {
    assert.deepEqual(BUILT_INS[name], colors, name);
    assert.deepEqual(derivedColors(colors), derived, name);
    assert.deepEqual(hardToRead(colors), hard, name);
  }
});

test('file names follow the app’s rules, and every download gets a usable one', () => {
  for (const { name, file } of vectors.download_names) {
    assert.equal(downloadName(name), file, name);
    assert.ok(isThemeFileName(file), file);
    // A browser may number a second download.
    assert.ok(isThemeFileName(file.replace('.json', ' (10).json')), file);
  }
  for (const name of vectors.file_names.accept) assert.ok(isThemeFileName(name), name);
  for (const name of vectors.file_names.reject) assert.ok(!isThemeFileName(name), JSON.stringify(name));
});

test('a font name stays one quoted CSS string', () => {
  assert.equal(cssFontFamily('Arial'), '"Arial", "Segoe UI", system-ui, sans-serif');
  assert.equal(cssFontFamily('a"; color:red; \\'), '"a\\"; color:red; \\\\", "Segoe UI", system-ui, sans-serif');
  assert.equal(cssFontFamily(undefined), '"Segoe UI", system-ui, sans-serif');
});

test('fields are trimmed as the app counts white space', () => {
  assert.equal(trim('\u00A0\u3000 a b \n'), 'a b');
  assert.equal(trim('\uFEFFa'), '\uFEFFa');
});
