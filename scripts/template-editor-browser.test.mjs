import test from 'node:test';
import assert from 'node:assert/strict';
import { templateLinks } from '../site/src/scripts/template.js';
import { runInBrowser, siteScript } from './headless-browser.mjs';

test('editor loads initial template hashes and handles real hashchange events without discarding dirty edits', { timeout: 80_000 }, (t) => {
  const first = { format: '%H:%M', font: 12, theme: 'dark' };
  const second = { format: '%g%V.%u', font: 11, theme: 'light' };
  const third = { format: '%d', font: 9, theme: 'taskbar' };
  // Actual browser elements and events exercise the editor and the links
  // themselves, without replacing DOM APIs.
  const output = runInBrowser(t, `<section><textarea id="format">%H</textarea>
      <input id="template-font" type="number" value="9">
      <select id="template-theme"><option>system</option><option>light</option><option>dark</option><option>taskbar</option></select>
      <ol id="format-parts"></ol><div id="token-palette"></div><div id="token-palette-short"></div>
      <select id="format-preset"><option value="%g%V.%u">Week</option><option value="%H:%M&#10;%g%V.%u">Time and week</option><option value="" disabled>Your own format</option></select>
      <span id="template-error"></span><span id="template-status"></span><span id="editor-status"></span>
      <span id="share-unavailable"></span>
      <input id="template-share"><a id="template-open"></a><input id="literal-text">
      ${['piece-left', 'piece-right', 'piece-remove', 'add-line', 'add-literal', 'copy-format', 'copy-template'].map(id => `<button id="${id}"></button>`).join('')}
      </section><output id="result" data-status="pending"></output>
      <script type="module">
        import { setupEditor } from ${siteScript('editor.js')};
        import { setupShare } from ${siteScript('share.js')};
        const result = document.getElementById('result');
        const first = ${JSON.stringify(first)}, second = ${JSON.stringify(second)}, third = ${JSON.stringify(third)};
        const secondHash = ${JSON.stringify(new URL(templateLinks(second).web).hash)};
        const thirdHash = ${JSON.stringify(new URL(templateLinks(third).web).hash)};
        const fields = () => ({ format: document.getElementById('format').value,
          font: Number(document.getElementById('template-font').value), theme: document.getElementById('template-theme').value });
        const check = (expected, label) => { if (JSON.stringify(fields()) !== JSON.stringify(expected)) throw Error(label); };
        const navigate = hash => new Promise((resolve, reject) => {
          const timeout = setTimeout(() => reject(Error('hashchange was not delivered')), 2000);
          window.addEventListener('hashchange', () => { clearTimeout(timeout); resolve(); }, { once: true });
          location.hash = hash;
        });
        try {
          let share, last;
          const editor = setupEditor(value => { last = value; share?.update(value && { clock: value }); });
          share = setupShare(editor);
          share.update(last && { clock: last });
          share.loadHash();
          const shared = () => document.getElementById('template-share').value;
          const open = document.getElementById('template-open');
          check(first, 'initial template hash was not loaded');
          if (shared() !== ${JSON.stringify(templateLinks(first).web)}) throw Error('share link: ' + shared());
          if (open.href !== ${JSON.stringify(templateLinks(first).app)}) throw Error('app link: ' + open.href);
          await navigate(secondHash);
          check(second, 'hashchange did not load the next template');
          document.getElementById('format').value = '%M';
          document.getElementById('format').dispatchEvent(new Event('input', { bubbles: true }));
          let prompts = 0;
          window.confirm = () => { prompts++; return false; };
          await navigate(thirdHash);
          check({ ...second, format: '%M' }, 'declining replacement discarded the dirty draft');
          if (prompts !== 1) throw Error('dirty hashchange did not ask for confirmation');
          window.confirm = () => { prompts++; return true; };
          await navigate(secondHash);
          check(second, 'confirmed replacement did not load the template');
          if (prompts !== 2) throw Error('confirmed hashchange did not ask for confirmation');
          const type = value => {
            document.getElementById('format').value = value;
            document.getElementById('format').dispatchEvent(new Event('input', { bubbles: true }));
          };
          // The drop-down fills in its format and says when it is another one.
          const preset = document.getElementById('format-preset');
          if (preset.value !== second.format) throw Error('the loaded format is not the chosen one');
          preset.selectedIndex = 1;
          preset.dispatchEvent(new Event('change', { bubbles: true }));
          check({ ...second, format: '%H:%M\\n%g%V.%u' }, 'choosing a format did not fill it in');
          if (document.getElementById('format-parts').children.length !== 8) throw Error('its pieces are not shown');
          document.querySelector('#token-palette-short button').click();
          if (document.getElementById('format').value !== '%H:%M\\n%g%V.%u%-H') throw Error('a piece was not added');
          if (preset.selectedIndex !== 2) throw Error('an own format is shown as a preset');
          type('%Q');
          if (shared() || open.hasAttribute('href') || !document.getElementById('copy-template').disabled) throw Error('an invalid format still has a link');
          if (!document.getElementById('share-unavailable').textContent) throw Error('no reason for the missing link');
          // The home page's link fills in the format, also one no template holds.
          await navigate('#format=%25a%0A%25b%0A%25d');
          if (document.getElementById('format').value !== '%a\\n%b\\n%d') throw Error('format from the home page: ' + document.getElementById('format').value);
          if (document.getElementById('template-error').textContent !== 'Use at most two lines.') throw Error('three lines are not explained');
          result.dataset.status = 'passed';
        } catch (error) { result.dataset.status = 'failed'; result.textContent = error.stack; }
      </script>  `, { hash: new URL(templateLinks(first).web).hash });
  if (output === undefined) return;
  assert.match(output, /<output id="result" data-status="passed">/, output);
});
