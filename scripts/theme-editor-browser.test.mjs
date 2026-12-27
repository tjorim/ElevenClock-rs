import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { BUILT_INS, parseTheme, themeFileText } from '../site/src/scripts/theme.js';
import { runInBrowser, siteScript } from './headless-browser.mjs';

// The page's own markup, without the build: Astro expressions are not needed by
// the script, which only looks up elements by id.
function controls() {
  const colors = ['background', 'text', 'muted_text', 'week_numbers', 'today', 'selected', 'border'].map(field => `
    <input id="pick-${field}" type="color"><input id="color-${field}" type="text"><p id="error-${field}"></p>`).join('');
  return `<div id="theme-preview"></div><p id="theme-contrast"></p><p id="theme-message"></p><p id="theme-live"></p>
    <button data-theme-name="Harbor"></button><button data-theme-name="Paper"></button>
    <input id="theme-file" type="file">
    <form class="theme-fields"><input id="theme-name" type="text"><p id="theme-name-error"></p>${colors}
    <input id="theme-font" type="text"><p id="theme-font-error"></p>
    <select id="theme-radius"><option value="">Usual</option>${Array.from({ length: 13 }, (_, i) => `<option>${i}</option>`).join('')}</select>
    <button id="theme-reset" type="button"></button></form>
    <p id="theme-error"></p><button id="theme-download"></button><button id="theme-copy"></button><textarea id="theme-text"></textarea>`;
}

test('the theme editor opens files, keeps edits when it refuses one and downloads what it shows', { timeout: 80_000 }, (t) => {
  const ocean = { name: 'Ocean <img src=x>', ...BUILT_INS.Forest, font: 'Arial', corner_radius: 0 };
  const output = runInBrowser(t, `${controls()}<output id="result" data-status="pending"></output>
      <script type="module">
        import { setupThemeEditor } from ${siteScript('theme-editor.js')};
        import { paintLook } from ${siteScript('calendar-view.js')};
        const result = document.getElementById('result');
        const $ = id => document.getElementById(id);
        const check = (actual, expected, label) => {
          if (actual !== expected) throw Error(label + ': ' + JSON.stringify(actual) + ' instead of ' + JSON.stringify(expected));
        };
        const type = (id, value) => { $(id).value = value; $(id).dispatchEvent(new Event('input', { bubbles: true })); };
        // The browser's clock is a virtual one that runs ahead while a file is still being
        // read. It stands still during a request, so each try makes one to let real time pass.
        const request = () => new Promise(done => {
          const real = new XMLHttpRequest();
          real.open('GET', ${siteScript('theme-editor.js')});
          real.onloadend = done;
          real.send();
        });
        const settle = async done => {
          for (let tries = 0; tries < 400; tries++) {
            if (done()) return;
            await request();
            await new Promise(r => setTimeout(r, 10));
          }
          throw Error('nothing happened; message: ' + $('theme-message').textContent);
        };
        const open = async (name, content) => {
          const transfer = new DataTransfer();
          transfer.items.add(new File([content], name, { type: 'application/json' }));
          $('theme-message').textContent = '';
          $('theme-file').files = transfer.files;
          $('theme-file').dispatchEvent(new Event('change'));
          await settle(() => $('theme-message').textContent);
        };
        const downloads = [];
        const createUrl = URL.createObjectURL.bind(URL);
        let blob;
        URL.createObjectURL = value => createUrl(blob = value);
        HTMLAnchorElement.prototype.click = function () { downloads.push({ name: this.download, blob }); };
        let prompts = 0, answer = false;
        window.confirm = () => { prompts++; return answer; };
        try {
          const themes = setupThemeEditor({ onLook: look => paintLook($('theme-preview'), look) });
          check($('theme-name').value, 'My Harbor', 'the first theme');
          check($('theme-live').textContent, '', 'nothing is announced on load');

          await open('ocean.json', ${JSON.stringify(themeFileText(ocean))});
          check(prompts, 0, 'an untouched theme is replaced without asking');
          check($('theme-name').value, ${JSON.stringify(ocean.name)}, 'the name of the opened file');
          check(document.querySelector('img'), null, 'the name stays text');
          check($('theme-font').value, 'Arial', 'font');
          check($('theme-radius').value, '0', 'corner radius');
          check($('theme-preview').style.getPropertyValue('--cal-background'), ${JSON.stringify(ocean.background)}, 'preview color');
          check($('theme-preview').style.getPropertyValue('--cal-radius'), '0px', 'preview corners');
          check($('theme-preview').style.fontFamily, 'Arial, "Segoe UI", system-ui, sans-serif', 'preview font');

          type('color-text', '#123');
          check($('theme-download').disabled, true, 'a color that is not one stops the download');
          check($('color-text').getAttribute('aria-invalid'), 'true', 'the field is marked');
          check($('theme-preview').style.getPropertyValue('--cal-text'), ${JSON.stringify(ocean.text)}, 'the preview keeps the last color');
          type('color-text', '#14261D');
          check($('theme-download').disabled, false, 'corrected');
          check($('theme-contrast').textContent, 'Hard to read on its background: text.', 'warning, which does not block');
          await settle(() => $('theme-live').textContent.includes('Hard to read'));

          await open('broken.json', '{"version":1,"name":"x","name":"y"}');
          check($('theme-message').textContent, 'broken.json was not opened. The field “name” is written twice. Your current edits were kept.', 'refusal');
          await open('large.json', ' '.repeat(8193));
          check($('theme-message').textContent.includes('larger than 8 KB'), true, 'size');
          await open('.hidden.json', ${JSON.stringify(themeFileText(ocean))});
          check($('theme-message').textContent.includes('file name is not allowed'), true, 'file name');
          check($('color-text').value, '#14261D', 'refused files keep the edits');
          check(prompts, 0, 'and do not ask');

          await open('ocean.json', ${JSON.stringify(themeFileText(ocean))});
          check(prompts, 1, 'unsaved edits are asked about');
          check($('color-text').value, '#14261D', 'and kept');
          document.querySelector('[data-theme-name="Paper"]').click();
          $('theme-reset').click();
          check(prompts, 3, 'starting over and Reset ask too');
          check($('color-text').value, '#14261D', 'still kept');

          $('theme-name').value = '  Deep Sea  ';
          type('theme-font', '');
          $('theme-download').click();
          check(downloads.length, 1, 'download');
          check(downloads[0].name, 'deep-sea.json', 'file name');
          let written;
          downloads[0].blob.text().then(text => { written = text; });
          await settle(() => written !== undefined);
          result.dataset.download = encodeURIComponent(written);
          check($('theme-text').value, written, 'the shown text is what is downloaded');

          answer = true;
          document.querySelector('[data-theme-name="Paper"]').click();
          check(prompts, 3, 'a downloaded theme is saved, so nothing is asked');
          check($('color-background').value, ${JSON.stringify(BUILT_INS.Paper.background)}, 'started from Paper');
          type('color-today', '#000000');
          $('theme-reset').click();
          check(prompts, 4, 'Reset asks');
          check($('color-today').value, ${JSON.stringify(BUILT_INS.Paper.today)}, 'and returns to the start');

          // Choosing own colors starts from the theme chosen before, unless
          // that would lose an edit.
          themes.startFrom('Harbor');
          check($('theme-name').value, 'My Harbor', 'an untouched theme follows the chosen one');
          type('color-today', '#000000');
          themes.startFrom('Paper');
          check($('theme-name').value, 'My Harbor', 'an edited one stays');
          check(prompts, 4, 'without asking');
          result.dataset.status = 'passed';
        } catch (error) { result.dataset.status = 'failed'; result.textContent = error.stack; }
      </script>`, { budget: 120_000 });
  if (output === undefined) return;
  const passed = output.match(/<output id="result" data-status="passed" data-download="([^"]*)">/);
  assert.ok(passed, output.slice(output.indexOf('<output')));
  const written = new TextEncoder().encode(decodeURIComponent(passed[1]));
  assert.deepEqual(parseTheme(written),
    { name: 'Deep Sea', ...BUILT_INS.Forest, text: '#14261D', corner_radius: 0 });

  // The real page has every element the script looks for.
  const page = readFileSync('site/src/pages/design.astro', 'utf8');
  for (const [, id] of controls().replace('id="theme-preview"', '').matchAll(/ id="([^"]+)"/g)) {
    const written = page.includes(`id="${id}"`) || /^(pick|color|error)-/.test(id) && page.includes(`id={\`${id.split('-')[0]}-\${field}\`}`);
    assert.ok(written, `the page has no #${id}`);
  }
});
