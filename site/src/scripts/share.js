// The links of the design page: making them and opening them. This is the one
// place that says what the page's link carries: the clock, and the calendar
// only when `design.calendar` is given, which makes it a version 2 link.
import { WEB_PREFIX, MAX_FORMAT_CHARS, sharedLinks, createTemplateLoader } from './template.js';

export const designLinks = ({ clock, calendar }) => sharedLinks({ ...clock, calendar });

// A link to the design page that only fills in the format field. It is for the
// home page, also while the format is not one a template can hold.
export const FORMAT_HASH = '#format=';

// `editor` is the clock format editor of editor.js. `onLoad` runs when the
// address has filled in the page. `calendar` is the page's calendar settings:
// `state()` to see whether they were edited, `write(calendar)` to fill them in.
export function setupShare(editor, onLoad = () => {}, calendar) {
  const status = document.getElementById('template-status');
  const shared = document.getElementById('template-share');
  const open = document.getElementById('template-open');
  const copy = document.getElementById('copy-template');
  const unavailable = document.getElementById('share-unavailable');
  let links;

  const load = createTemplateLoader(
    () => ({ ...editor.read(), calendar: calendar?.state() }),
    template => {
      editor.write(template);
      if (template.calendar) calendar?.write(template.calendar);
    },
    () => window.confirm('Replace your current edits with this shared template?'),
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
      status.textContent = links.web.includes('#template=2&')
        ? 'Template link copied. It includes your format text, font size and calendar. ElevenClock-rs 0.5.0 cannot open it.'
        : 'Template link copied. It includes your format text and font size.';
    } catch {
      status.textContent = 'Clipboard unavailable. Select the text and copy it manually.';
      shared.focus();
      shared.select();
    }
  });
  // The browser does not say whether anything opened, so always say what to do if not.
  open.addEventListener('click', () => {
    if (links) status.textContent = 'If the app did not open, turn on Open template links on the General page of its Settings, then try again.';
  });

  return {
    // `design` is { clock, calendar? }, or `undefined` while it cannot be
    // shared; `why` then says what to correct.
    update(design, why = 'No link yet: correct the format or size on the Clock tab.') {
      let failure = why;
      try { links = design && designLinks(design); }
      catch (error) { links = undefined; failure = error.message; }
      shared.value = links?.web ?? '';
      if (links) open.href = links.app;
      else open.removeAttribute('href');
      open.setAttribute('aria-disabled', String(!links));
      copy.disabled = !links;
      unavailable.textContent = links ? '' : failure;
    },
    loadHash,
  };
}
