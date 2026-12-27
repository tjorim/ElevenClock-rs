import {
  BUILT_INS, COLOR_FIELDS, MAX_BYTES, ThemeError, parseTheme, themeFileText, downloadName, isThemeFileName,
  derivedColors, hardToRead, cssFontFamily, checkName, checkColor, checkFont, trim,
} from './theme.js';

export function setupThemeEditor() {
  const byId = id => document.getElementById(id);
  const preview = byId('theme-preview'), name = byId('theme-name'), font = byId('theme-font'), radius = byId('theme-radius');
  const file = byId('theme-file'), text = byId('theme-text'), message = byId('theme-message'), live = byId('theme-live');
  const contrast = byId('theme-contrast'), problem = byId('theme-error');
  const download = byId('theme-download'), copy = byId('theme-copy');
  const inputs = Object.fromEntries(COLOR_FIELDS.map(field => [field, byId(`color-${field}`)]));
  const pickers = Object.fromEntries(COLOR_FIELDS.map(field => [field, byId(`pick-${field}`)]));

  // The fields as they are on screen.
  const read = () => ({
    name: name.value,
    ...Object.fromEntries(COLOR_FIELDS.map(field => [field, inputs[field].value])),
    font: font.value,
    radius: radius.value,
  });
  // `start` is what Reset returns to; `saved` is what may be replaced without asking.
  let start, saved, theme, opening = 0;
  // The preview keeps the last color that could be read.
  const shown = { ...BUILT_INS.Harbor };

  // Spoken only once the typing or dragging has paused, and only when it changed.
  let spoken = '', timer;
  function speak(words) {
    clearTimeout(timer);
    timer = setTimeout(() => {
      if (words !== spoken) live.textContent = spoken = words;
    }, 700);
  }

  function field(input, errorId, check) {
    let failure = '';
    try { check(); } catch (error) {
      if (!(error instanceof ThemeError)) throw error;
      failure = error.message;
    }
    byId(errorId).textContent = failure;
    if (failure) input.setAttribute('aria-invalid', 'true');
    else input.removeAttribute('aria-invalid');
    return failure;
  }

  function refresh() {
    const failures = [];
    const next = { name: trim(name.value) };
    failures.push(field(name, 'theme-name-error', () => checkName(next.name)));
    for (const key of COLOR_FIELDS) {
      const value = trim(inputs[key].value);
      const failure = field(inputs[key], `error-${key}`, () => {
        try { checkColor(value, key); }
        catch { throw new ThemeError(`color:${key}`, 'Write the color as #RRGGBB, such as #1A2B3C.'); }
      });
      failures.push(failure);
      next[key] = value;
      if (!failure) {
        shown[key] = value;
        pickers[key].value = value.toLowerCase();
      }
    }
    const family = trim(font.value);
    const fontFailure = field(font, 'theme-font-error', () => { if (family) checkFont(family); });
    failures.push(fontFailure);
    if (family) next.font = family;
    if (radius.value !== '') next.corner_radius = Number(radius.value);

    theme = failures.some(Boolean) ? undefined : next;
    text.value = theme ? themeFileText(theme) : '';
    download.disabled = copy.disabled = !theme;
    download.textContent = theme ? `Download ${downloadName(theme.name)}` : 'Download theme';
    problem.textContent = theme ? '' : 'Correct the marked fields to download the theme.';

    const derived = derivedColors(shown);
    for (const [key, value] of Object.entries({ ...shown, ...derived })) {
      preview.style.setProperty(`--cal-${key.replace('_', '-')}`, value);
    }
    preview.classList.toggle('cal-outline-hover', derived.hover === shown.background.toUpperCase());
    const corners = next.corner_radius ?? 4;
    preview.style.setProperty('--cal-radius', `${corners}px`);
    // Today's ring is drawn around its radius, so its outside is a pixel rounder;
    // a square corner stays square.
    preview.style.setProperty('--cal-ring-radius', `${corners && corners + 1}px`);
    // Set through the style API with a quoted name, so that it stays a name.
    preview.style.fontFamily = cssFontFamily(fontFailure ? '' : family);

    const hard = hardToRead(shown);
    contrast.textContent = hard.length
      ? `Hard to read on its background: ${hard.join(', ')}.`
      : 'All text is easy to read on the background.';
    contrast.classList.toggle('theme-warning', hard.length > 0);
    speak([problem.textContent, ...failures.filter(Boolean).slice(0, 1), contrast.textContent].filter(Boolean).join(' '));
  }

  const dirty = () => JSON.stringify(read()) !== saved;
  const mayReplace = () => !dirty() || window.confirm('Replace your unsaved theme edits?');

  function show(values) {
    name.value = values.name;
    for (const key of COLOR_FIELDS) inputs[key].value = values[key];
    font.value = values.font;
    radius.value = values.radius;
    refresh();
  }
  function load(values) {
    show(values);
    start = read();
    saved = JSON.stringify(start);
  }
  const fromBuiltIn = builtIn => ({ name: `My ${builtIn}`, ...BUILT_INS[builtIn], font: '', radius: '' });
  const fromFile = document => ({ ...document, font: document.font ?? '', radius: String(document.corner_radius ?? '') });

  for (const button of document.querySelectorAll('[data-theme-name]')) {
    button.addEventListener('click', () => {
      const builtIn = button.dataset.themeName;
      opening++;
      if (!mayReplace()) { message.textContent = 'Your current edits were kept.'; return; }
      load(fromBuiltIn(builtIn));
      message.textContent = `Started from ${builtIn}.`;
    });
  }

  file.addEventListener('change', async () => {
    const chosen = file.files[0];
    // So that choosing the same file again, after saving it, opens it again.
    file.value = '';
    if (!chosen) return;
    const attempt = ++opening;
    let opened;
    try {
      // The app lists only these names, and reads no more than this.
      if (!isThemeFileName(chosen.name)) throw new ThemeError('file-name', 'The file name is not allowed. It must end in .json, be at most 64 characters and not start with a dot.');
      if (chosen.size > MAX_BYTES) throw new ThemeError('too-large', 'The file is larger than 8 KB.');
      opened = parseTheme(new Uint8Array(await chosen.arrayBuffer()));
    } catch (error) {
      if (attempt !== opening) return;
      const why = error instanceof ThemeError ? error.message : 'The file cannot be read.';
      message.textContent = `${chosen.name} was not opened. ${why} Your current edits were kept.`;
      return;
    }
    if (attempt !== opening) return;
    if (!mayReplace()) { message.textContent = 'Your current edits were kept.'; return; }
    load(fromFile(opened));
    message.textContent = `Opened ${chosen.name}.`;
  });

  byId('theme-reset').addEventListener('click', () => {
    if (!mayReplace()) return;
    opening++;
    show(start);
    saved = JSON.stringify(start);
    message.textContent = 'Reset to where you started.';
  });

  download.addEventListener('click', () => {
    if (!theme) return;
    const link = document.createElement('a');
    link.href = URL.createObjectURL(new Blob([text.value], { type: 'application/json' }));
    link.download = downloadName(theme.name);
    link.click();
    // Not at once: the browser may still be reading it.
    setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
    saved = JSON.stringify(read());
    message.textContent = `Downloaded ${link.download}. Put it in the themes folder.`;
  });
  copy.addEventListener('click', async () => {
    if (!theme) return;
    const copied = JSON.stringify(read()), content = text.value;
    try {
      await navigator.clipboard.writeText(content);
      saved = copied;
      message.textContent = 'Theme text copied.';
    } catch {
      message.textContent = 'Clipboard unavailable. Select the text and copy it manually.';
      text.focus();
      text.select();
    }
  });

  // Enter in a field must not submit the form and reload the page.
  document.querySelector('.theme-fields').addEventListener('submit', event => event.preventDefault());
  for (const input of [name, font, ...Object.values(inputs)]) input.addEventListener('input', refresh);
  radius.addEventListener('change', refresh);
  for (const key of COLOR_FIELDS) {
    pickers[key].addEventListener('input', () => {
      inputs[key].value = pickers[key].value.toUpperCase();
      refresh();
    });
  }
  load(fromBuiltIn('Harbor'));
  // Nothing is announced for how the page starts.
  clearTimeout(timer);
  spoken = contrast.textContent;
}
