// The links of the design page: making them and opening them. This is the one
// place that says what the page's link carries: the clock only, as version 1.
// template.js also has the version with the calendar (sharedLinks and
// parseSharedLink), which the page does not offer until the app opens it.
import { WEB_PREFIX, MAX_FORMAT_CHARS, templateLinks, createTemplateLoader } from './template.js';

export const designLinks = design => templateLinks(design.clock);

// A link to the design page that only fills in the format field. It is for the
// home page, also while the format is not one a template can hold.
export const FORMAT_HASH = '#format=';

// `editor` is the clock format editor of editor.js. `onLoad` runs when the
// address has filled in the page.
export function setupShare(editor, onLoad = () => {}) {
  const status = document.getElementById('template-status');
  const shared = document.getElementById('template-share');
  const open = document.getElementById('template-open');
  const copy = document.getElementById('copy-template');
  const unavailable = document.getElementById('share-unavailable');
  let links;

  const load = createTemplateLoader(
    editor.read,
    template => editor.write(template),
    () => window.confirm('Replace your current format and size edits with this shared template?'),
  );
  function loadHash() {
    if (location.hash.startsWith(FORMAT_HASH)) {
      let format;
      try { format = decodeURIComponent(location.hash.slice(FORMAT_HASH.length)); }
      catch { return; }
      if ([...format].length > MAX_FORMAT_CHARS) return;
      editor.write({ format });
      onLoad();
    }
    if (!location.hash.startsWith('#template=')) return;
    try {
      if (!load(WEB_PREFIX + location.hash.slice(1))) {
        status.textContent = 'Shared template not loaded. Your current edits were kept.';
        return;
      }
      onLoad();
      status.textContent = 'Shared template loaded. Review it here or open it in the app.';
    } catch (failure) { status.textContent = failure.message; }
  }
  window.addEventListener('hashchange', loadHash);

  copy.addEventListener('click', async () => {
    if (!links) return;
    try {
      await navigator.clipboard.writeText(links.web);
      status.textContent = 'Template link copied. It includes your format text and font size.';
    } catch {
      status.textContent = 'Clipboard unavailable. Select the text and copy it manually.';
      shared.focus();
      shared.select();
    }
  });
  // The browser does not say whether anything opened, so always say what to do if not.
  open.addEventListener('click', () => {
    if (links) status.textContent = 'If the app did not open, choose Enable template links in its Settings → Templates, then try again.';
  });

  return {
    // `design` is { clock }, or `undefined` while the clock cannot be shared.
    update(design) {
      links = design && designLinks(design);
      shared.value = links?.web ?? '';
      if (links) open.href = links.app;
      else open.removeAttribute('href');
      open.setAttribute('aria-disabled', String(!links));
      copy.disabled = !links;
      unavailable.textContent = links ? '' : 'No link yet: correct the format or size on the Clock tab.';
    },
    loadHash,
  };
}
