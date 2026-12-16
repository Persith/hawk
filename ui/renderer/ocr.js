/* Hawk panel (src/renderer): the Coletor de texto (Ctrl+Alt+T, src-tauri/src/ocr.rs) under the closed notch.
   - While selecting: a hint under the notch (drag to select, right button to start again, Esc to leave).
   - A text read: it is already on the clipboard; the notch grows for a moment saying so (with its first line)
     and the eyes turn yellow for 2.5 s, blink, and go back.
   - Ctrl+Alt+Y opens the list of the last 6 texts, newest first: each shows its first line ("..." when there is
     more) with a button that opens the whole text in a window and one that copies it again. It closes like the
     colour list: 2.5 s after a copy, on Ctrl+Alt+Y again, or when another window is clicked.
   Uses picker.js's helpers (textBlock, holdEyes, COPY_ICON, CHECK_ICON). */

let ocrOn = false;
let textListOpen = false;
let textListTimer = null;
const COPIED_EYES = '#ffd60a'; // yellow

const TEXT_ICON = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 7V5h14v2M12 5v14M9 19h6"/></svg>';
const VIEW_ICON = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12z"/><circle cx="12" cy="12" r="3"/></svg>';

function textIcon() {
  const s = document.createElement('span');
  s.className = 'bt-icon ocr-icon';
  s.innerHTML = TEXT_ICON;
  return s;
}
const ocrFirstLine = (t) => {
  const lines = String(t || '').split(/\r?\n/);
  return lines[0] + (lines.length > 1 ? '...' : '');
};
const ocrSizeOf = (t) => {
  const lines = String(t).split(/\r?\n/).length;
  return `${lines} ${lines === 1 ? 'linha' : 'linhas'} · ${String(t).length} caracteres`;
};
const textsKey = () => (typeof shortcutLabel === 'function' && shortcutLabel('texts')) || 'Ctrl+Alt+Y';

// ---------------------------------------------------------------- the list (Ctrl+Alt+Y)

function closeTextList() {
  clearTimeout(textListTimer);
  if (!textListOpen) return;
  textListOpen = false;
  island.classList.remove('ocr-list');
  endBt();
}

function textRow(text, i) {
  const row = document.createElement('div');
  row.className = 'bt-row pick-row';
  const view = document.createElement('button');
  view.className = 'bt-set pick-copy';
  view.title = 'Ver o texto completo';
  view.innerHTML = VIEW_ICON;
  view.addEventListener('click', (e) => { e.stopPropagation(); api.ocrView(i); });
  const copy = document.createElement('button');
  copy.className = 'bt-set pick-copy';
  copy.title = 'Copiar de novo';
  copy.innerHTML = COPY_ICON;
  copy.addEventListener('click', async (e) => {
    e.stopPropagation();
    const ok = await api.ocrCopy(i);
    if (!ok) return;
    copy.classList.add('done');
    copy.innerHTML = `${CHECK_ICON}<span>Copiado</span>`;
    holdEyes(COPIED_EYES);
    clearTimeout(textListTimer);
    textListTimer = setTimeout(closeTextList, 2500);
  });
  row.append(textIcon(), textBlock(ocrFirstLine(text), ocrSizeOf(text)), view, copy);
  return row;
}

function showTextList(list) {
  closeTextList();
  if (typeof closeColorList === 'function') closeColorList();
  let rows;
  if (!list || !list.length) {
    const none = document.createElement('div');
    none.className = 'bt-row bt-none';
    const key = (typeof shortcutLabel === 'function' && shortcutLabel('ocr')) || 'Ctrl+Alt+T';
    none.textContent = `Nenhum texto ainda: ${key} coleta um`;
    rows = [none];
  } else {
    rows = list.map(textRow);
  }
  showBt(rows, { ms: 24 * 60 * 60 * 1000, list: true }); // closes only by the rules above
  if (!island.classList.contains('bt-peeking')) return; // the panel is open: nothing shown
  textListOpen = true;
  island.classList.add('pick-list', 'ocr-list');
  api.focus(true); // so a click on another window takes the focus away, which closes the list
}

api.onOcrListShow && api.onOcrListShow((list) => {
  if (textListOpen) { closeTextList(); return; } // Ctrl+Alt+Y again
  if (ocrOn || (typeof pickerOn !== 'undefined' && pickerOn)) return; // capturing: the list waits
  showTextList(list);
});
window.addEventListener('blur', () => { if (textListOpen) closeTextList(); });
// started from the full menu's card, Hawk's own window has the focus and gets the Esc: it leaves the selection
window.addEventListener('keydown', (e) => { if (e.key === 'Escape' && ocrOn) { e.preventDefault(); api.ocrToggle(); } }, true);

// ---------------------------------------------------------------- selecting and reading

api.onOcr && api.onOcr((p) => {
  if (!p || !p.on) {
    if (!ocrOn) return;
    ocrOn = false;
    island.classList.remove('ocr-on');
    endBt();
    return;
  }
  ocrOn = true;
  closeTextList();
  if (typeof closeColorList === 'function') closeColorList();
  if (expanded) setExpanded(false);
  island.classList.add('ocr-on');
  const row = document.createElement('div');
  row.className = 'bt-row';
  const shot = p.mode === 'shot'; // the Captura de Tela uses the same selection (shot.rs)
  row.append(shot ? shotIcon() : textIcon(), textBlock(`${shot ? 'Captura de Tela' : 'Coletor de texto'}: clique e arraste para selecionar`,
    'Botão direito (segurando o esquerdo) cancela a seleção · Esc sai'));
  showBt([row], { ms: 10 * 60 * 1000 });
});

// ---------------------------------------------------------------- Captura de Tela (Ctrl+Alt+S): copied / saved

const SHOT_ICON = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 8.5A1.5 1.5 0 0 1 5.5 7h2l1.5-2h6l1.5 2h2A1.5 1.5 0 0 1 20 8.5v9a1.5 1.5 0 0 1-1.5 1.5h-13A1.5 1.5 0 0 1 4 17.5z"/><circle cx="12" cy="13" r="3.4"/></svg>';
function shotIcon() {
  const s = document.createElement('span');
  s.className = 'bt-icon ocr-icon shot-icon';
  s.innerHTML = SHOT_ICON;
  return s;
}
api.onShotDone && api.onShotDone((d) => {
  const row = document.createElement('div');
  row.className = 'bt-row';
  const name = d && d.path ? String(d.path).split(/[\\/]/).pop() : '';
  row.append(shotIcon(), d && d.kind === 'saved'
    ? textBlock('Captura salva', name)
    : textBlock('Captura copiada', 'Ctrl+V cola a imagem'));
  holdEyes('#64d2ff');
  showBt([row], { ms: 2500 });
});

api.onOcrDone && api.onOcrDone((d) => {
  const row = document.createElement('div');
  row.className = 'bt-row';
  if (d && d.ok) {
    row.append(textIcon(), textBlock(`Texto copiado: ${ocrFirstLine(d.text)}`, `Ctrl+V cola · ${textsKey()} abre a lista`));
    holdEyes(COPIED_EYES);
  } else {
    row.append(textIcon(), textBlock((d && d.error) || 'Nenhum texto encontrado', 'Tente de novo selecionando só o texto'));
  }
  showBt([row], { ms: 2500 });
});
