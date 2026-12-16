/* Hawk panel (src/renderer): the Coletor de Cor (Ctrl+Alt+C, src-tauri/src/picker.rs) under the closed notch.
   - While it is on: the eyes take the colour under the mouse, live, and the notch shows it (HEX / RGB) with how
     to use it. A click takes it, straight to the clipboard: the notch confirms for a moment (no list opens).
   - Ctrl+Alt+V opens the list of the last 8 colours, newest first, one under the other, each with a button that
     copies its HEX (RGB is just shown). It closes: 2.5 s after a copy, on Ctrl+Alt+V again, or when another
     window is clicked. After a copy the eyes take that colour for 2.5 s, blink, and go back. */

let pickerOn = false;
let colorListOpen = false;
let pickRow = null;
let eyeTimer = null;
let listCloseTimer = null;

const COPY_ICON = '<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="8" y="8" width="12" height="12" rx="2.5"/><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"/></svg>';
const CHECK_ICON = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 12.5l4.5 4.5L19 7.5"/></svg>';

function swatch(hex) {
  const s = document.createElement('span');
  s.className = 'bt-icon pick-swatch';
  s.style.background = hex;
  return s;
}
function textBlock(title, sub) {
  const text = document.createElement('span');
  text.className = 'bt-text';
  const b = document.createElement('b');
  b.className = 'ellipsis';
  b.textContent = title;
  const small = document.createElement('small');
  small.className = 'ellipsis';
  small.textContent = sub;
  text.append(b, small);
  return text;
}

// the live row while picking
function livePickRow() {
  const row = document.createElement('div');
  row.className = 'bt-row pick-live';
  const hint = document.createElement('span');
  hint.className = 'pick-hint';
  hint.textContent = 'roda: + / − zoom · clique: pegar · Esc';
  row.append(swatch('#000'), textBlock('', ''), hint);
  return row;
}

// ---------------------------------------------------------------- the eyes in a colour for a moment

function holdEyes(hex) {
  clearTimeout(eyeTimer);
  island.classList.remove('eye-blink');
  island.classList.add('eye-hold');
  island.style.setProperty('--eye', hex);
  eyeTimer = setTimeout(() => {
    island.classList.add('eye-blink'); // both eyes blink once, then back to their own colour
    eyeTimer = setTimeout(() => {
      island.classList.remove('eye-hold', 'eye-blink');
      if (!pickerOn) island.style.removeProperty('--eye');
    }, 420);
  }, 2500);
}

// ---------------------------------------------------------------- the list (Ctrl+Alt+V)

function closeColorList() {
  clearTimeout(listCloseTimer);
  if (!colorListOpen) return;
  colorListOpen = false;
  endBt();
}

function colorRow(c) {
  const row = document.createElement('div');
  row.className = 'bt-row pick-row';
  const copy = document.createElement('button');
  copy.className = 'bt-set pick-copy';
  const value = c.hex.replace('#', ''); // just the value (some apps refuse a pasted "#")
  copy.title = `Copiar ${value}`;
  copy.innerHTML = COPY_ICON;
  copy.addEventListener('click', async (e) => {
    e.stopPropagation();
    const ok = await api.pickerCopy(value); // always the HEX, without the #
    if (!ok) return;
    copy.classList.add('done');
    copy.innerHTML = `${CHECK_ICON}<span>Copiado</span>`;
    holdEyes(c.hex);
    clearTimeout(listCloseTimer);
    listCloseTimer = setTimeout(closeColorList, 2500);
  });
  row.append(swatch(c.hex), textBlock(c.hex, `RGB ${c.r}, ${c.g}, ${c.b}`), copy);
  return row;
}

function showColorList(list) {
  closeColorList();
  let rows;
  if (!list || !list.length) {
    const none = document.createElement('div');
    none.className = 'bt-row bt-none';
    none.textContent = 'Nenhuma cor ainda: Ctrl+Alt+C pega uma';
    rows = [none];
  } else {
    rows = list.map(colorRow);
  }
  showBt(rows, { ms: 24 * 60 * 60 * 1000, list: true }); // closes only by the rules above
  if (!island.classList.contains('bt-peeking')) return; // the panel is open: nothing shown
  colorListOpen = true;
  island.classList.add('pick-list');
  api.focus(true); // so a click on another window takes the focus away, which closes the list
}

api.onPickerListShow && api.onPickerListShow((list) => {
  if (colorListOpen) { closeColorList(); return; } // Ctrl+Alt+V again
  if (pickerOn) return; // capturing: the list waits
  showColorList(list);
});
// another window clicked (Hawk lost the focus): the list closes
window.addEventListener('blur', () => { if (colorListOpen) closeColorList(); });

// ---------------------------------------------------------------- capturing

api.onPicker((p) => {
  if (!p || !p.on) {
    pickerOn = false;
    pickRow = null;
    island.classList.remove('picking');
    if (!island.classList.contains('eye-hold')) island.style.removeProperty('--eye');
    endBt();
    return;
  }
  if (!pickerOn) {
    pickerOn = true;
    closeColorList();
    if (expanded) setExpanded(false);
    island.classList.add('picking');
    pickRow = livePickRow();
    showBt([pickRow], { ms: 10 * 60 * 1000 });
  }
  island.style.setProperty('--eye', p.hex); // the eyes take the colour under the mouse
  if (pickRow) {
    pickRow.querySelector('.pick-swatch').style.background = p.hex;
    pickRow.querySelector('b').textContent = p.hex;
    pickRow.querySelector('small').textContent = `RGB ${p.r}, ${p.g}, ${p.b}${p.zoom ? ` · zoom ${p.zoom}x` : ''}`;
  }
});
// a colour taken: already on the clipboard (HEX without #); a short confirmation, the eyes keep it 2.5 s and blink
api.onPickerPicked((p) => {
  const row = document.createElement('div');
  row.className = 'bt-row pick-row';
  const key = (typeof shortcutLabel === 'function' && shortcutLabel('colors')) || 'Ctrl+Alt+V';
  const title = p.copied ? `Cor copiada: ${p.hex.replace('#', '')}` : `Cor capturada: ${p.hex}`;
  row.append(swatch(p.hex), textBlock(title, `RGB ${p.r}, ${p.g}, ${p.b} · ${p.copied ? 'Ctrl+V cola · ' : ''}${key} abre a lista`));
  showBt([row], { ms: 2500 });
  holdEyes(p.hex);
});
