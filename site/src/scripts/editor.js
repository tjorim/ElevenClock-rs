// The clock format editor: the pieces, the plain field and the size.
import { TOKENS, MAX_FORMAT_CHARS, splitFormat, validateTemplate } from './template.js';

// `onChange(value)` gets the checked { format, font }, or `undefined`
// while a field cannot be used; the error field says why.
export function setupEditor(onChange) {
  const input = document.getElementById('format');
  const preset = document.getElementById('format-preset');
  const parts = document.getElementById('format-parts');
  const font = document.getElementById('template-font');
  const error = document.getElementById('template-error');
  const status = document.getElementById('editor-status');
  // Oversized input is left to validateTemplate to reject; it is never split into chips.
  const piecesOf = text => [...text].length > MAX_FORMAT_CHARS ? [] : splitFormat(text);
  let pieces = piecesOf(input.value), selected = -1;
  const MARKS = { '%{': 'Second time zone starts %{', '%}': 'Second time zone ends %}' };
  const describe = piece => piece === '\n' ? 'New line' : MARKS[piece] ?? piece.startsWith('%') ? `${TOKENS[piece.slice(1)] ?? 'Token'} ${piece}` : `Text: ${piece}`;
  function draw() {
    parts.replaceChildren();
    pieces.forEach((piece, index) => {
      const li = document.createElement('li');
      const chip = document.createElement('button');
      chip.type = 'button'; chip.draggable = true; chip.textContent = describe(piece);
      chip.setAttribute('aria-pressed', String(index === selected));
      chip.addEventListener('click', () => { selected = index; draw(); parts.children[index]?.firstChild.focus(); });
      chip.addEventListener('dragstart', event => event.dataTransfer.setData('application/x-elevenclock-piece', JSON.stringify({ index })));
      li.addEventListener('dragover', event => event.preventDefault());
      li.addEventListener('drop', event => drop(event, index));
      li.append(chip); parts.append(li);
    });
    for (const id of ['piece-left', 'piece-right', 'piece-remove']) document.getElementById(id).disabled = selected < 0;
    document.getElementById('piece-left').disabled ||= selected === 0;
    document.getElementById('piece-right').disabled ||= selected === pieces.length - 1;
  }
  function refresh(fromInput = false) {
    if (fromInput) { pieces = piecesOf(input.value); selected = -1; }
    else input.value = pieces.join('');
    draw(); error.textContent = '';
    // The last option, which cannot be chosen, stands for any other format.
    preset.value = [...preset.options].some(option => option.value === input.value) ? input.value : '';
    let value;
    try {
      value = validateTemplate({ format: input.value, font: font.value });
      input.removeAttribute('aria-invalid');
    } catch (failure) { error.textContent = failure.message; input.setAttribute('aria-invalid', 'true'); }
    document.getElementById('copy-format').disabled = !value;
    onChange(value);
  }
  function add(piece) {
    const index = selected < 0 ? pieces.length : selected + 1;
    pieces.splice(index, 0, piece); selected = index; refresh();
  }
  function drop(event, index) {
    event.preventDefault(); event.stopPropagation();
    try {
      const raw = event.dataTransfer.getData('application/x-elevenclock-piece');
      if (raw.length > 128) return;
      const payload = JSON.parse(raw);
      if (Number.isInteger(payload.index) && payload.index >= 0 && payload.index < pieces.length) {
        const [piece] = pieces.splice(payload.index, 1);
        index -= payload.index < index ? 1 : 0;
        pieces.splice(index, 0, piece); selected = index;
      } else if (typeof payload.token === 'string' && payload.token in TOKENS) {
        pieces.splice(index, 0, `%${payload.token}`); selected = index;
      }
      refresh();
    } catch { /* Ignore external or malformed drag payloads. */ }
  }
  const palette = document.getElementById('token-palette');
  const shortPalette = document.getElementById('token-palette-short');
  for (const [token, label] of Object.entries(TOKENS)) {
    const button = document.createElement('button');
    button.type = 'button'; button.draggable = true; button.textContent = `${label} %${token}`;
    button.addEventListener('click', () => add(`%${token}`));
    button.addEventListener('dragstart', event => event.dataTransfer.setData('application/x-elevenclock-piece', JSON.stringify({ token })));
    (token.startsWith('-') ? shortPalette : palette).append(button);
  }
  const zone = document.createElement('button');
  zone.type = 'button'; zone.textContent = 'Second time zone %{%H:%M%}';
  zone.addEventListener('click', () => {
    const index = selected < 0 ? pieces.length : selected + 1;
    const part = splitFormat('%{%H:%M%}');
    pieces.splice(index, 0, ...part); selected = index + part.length - 1; refresh();
  });
  palette.append(zone);
  parts.addEventListener('dragover', event => event.preventDefault());
  parts.addEventListener('drop', event => drop(event, pieces.length));
  for (const [id, direction] of [['piece-left', -1], ['piece-right', 1]]) {
    document.getElementById(id).addEventListener('click', () => {
      const next = selected + direction;
      if (selected < 0 || next < 0 || next >= pieces.length) return;
      [pieces[selected], pieces[next]] = [pieces[next], pieces[selected]];
      selected = next; refresh(); status.textContent = 'Selected piece moved.';
      if (document.getElementById(id).disabled) parts.children[selected]?.firstChild.focus();
    });
  }
  document.getElementById('piece-remove').addEventListener('click', () => {
    if (selected >= 0) {
      pieces.splice(selected, 1); selected = Math.min(selected, pieces.length - 1); refresh();
      if (selected < 0) palette.firstChild.focus();
    }
  });
  document.getElementById('add-line').addEventListener('click', () => add('\n'));
  document.getElementById('add-literal').addEventListener('click', () => {
    const text = document.getElementById('literal-text');
    if (text.value) { add(text.value.replace(/%/g, '%%')); text.value = ''; }
  });
  input.addEventListener('input', () => refresh(true));
  font.addEventListener('input', () => refresh());
  preset.addEventListener('change', () => { input.value = preset.value; refresh(true); });
  document.getElementById('copy-format').addEventListener('click', async () => {
    try { await navigator.clipboard.writeText(input.value); status.textContent = 'Format copied. Paste it into the app’s format editor.'; }
    catch { status.textContent = 'Clipboard unavailable. Select the text and copy it manually.'; input.focus(); input.select(); }
  });
  refresh(true);

  return {
    // What is in the fields, checked or not.
    read: () => ({ format: input.value, font: font.value }),
    write(value) {
      input.value = value.format;
      if (value.font !== undefined) font.value = String(value.font);
      refresh(true);
    },
  };
}
