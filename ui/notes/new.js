/* Hawk · Nova nota: opened directly into Lembrete or A Fazer (`new.html?kind=lembrete|todo`), chosen inside the
   Hawk panel. Salvar (or Ctrl+Enter) rolls up the sheet and places the note on the right edge of the screen. */
if (!window.notes) {
  window.notes = {
    state: async () => ({ notes: [], full: false }),
    create: async (k, t, items) => ({ ok: true, kind: k, text: t, items }),
    closeNew: () => {},
  };
}
const $ = (id) => document.getElementById(id);
const COLORS = ['#85A4E6', '#D8B006', '#23B089', '#d3b9d4'];
const requestedKind = new URLSearchParams(location.search).get('kind');
let kind = requestedKind === 'todo' ? 'todo' : 'lembrete';
const items = [];

function show(step) {
  document.querySelectorAll('.step').forEach((s) => { s.hidden = s.dataset.step !== step; });
  const creating = step === 'lembrete' || step === 'todo';
  $('save').hidden = !creating;
  if ($('saveHint')) $('saveHint').hidden = !creating;
  $('ok').hidden = step !== 'full';
  $('msg').textContent = '';
  check();
  if (step === 'lembrete') setTimeout(() => $('text').focus(), 30);
  if (step === 'todo') setTimeout(() => { if (!items.length) addItem(); else renderItems(items.length - 1); }, 30);
}
// the reminder's text, as saved: simple markdown (note-format.js) from what the editor shows formatted
const MAX_MD_LEN = 4000;
const textMd = () => window.noteFormat.fromDom($('text'));
// Salvar only with something to save: a text (not too long), or at least one item
function check() {
  if (kind === 'lembrete') {
    const md = textMd();
    $('text').classList.toggle('empty', !$('text').textContent.trim() && !$('text').querySelector('li, h3'));
    $('save').disabled = !md.trim() || md.length > MAX_MD_LEN;
    const long = md.length > MAX_MD_LEN;
    if (long) $('msg').textContent = 'Texto muito longo';
    else if ($('msg').textContent === 'Texto muito longo') $('msg').textContent = '';
    return;
  }
  $('save').disabled = kind === 'todo' ? !items.some((t) => t.trim()) : true;
}

// the formatting bar (note-editor.js, the same as in a note's Editar); here its names show as the usual tooltip
const rich = window.noteEditor.mount({
  editor: $('text'), bar: $('fmtBar'), linkBar: $('linkBar'), linkUrl: $('linkUrl'), linkOk: $('linkOk'), linkCancel: $('linkCancel'),
  isActive: () => kind === 'lembrete',
  onChange: check,
  onMsg: (m) => { $('msg').textContent = m; },
});
document.querySelectorAll('[data-tip]').forEach((b) => { b.title = b.dataset.tip; });

// the checklist: each item a field; + (or Enter in an item) makes a new one with the cursor in it, scrolled into
// view; × removes one
const DOT = '<svg class="dot" viewBox="0 0 24 24"><path class="ink" d="M5 6c4.6-.4 9.4-.3 14 .2.4 4.2.3 8.4-.2 12.6-4.5.4-9 .4-13.5-.1C4.9 14.6 4.7 10.3 5 6z"/></svg>';
const X = '<svg viewBox="0 0 24 24"><path class="ink" d="M6 6.5c4 3.6 8 7.6 12 11.2M17.6 6.2C13.4 9.8 9.8 13.6 6.3 17.8"/></svg>';
function renderItems(focus) {
  $('items').replaceChildren(...items.map((t, i) => {
    const li = document.createElement('li');
    li.innerHTML = DOT;
    const input = document.createElement('input');
    input.value = t;
    input.maxLength = 200;
    input.placeholder = 'Escreva o item…';
    input.addEventListener('input', () => { items[i] = input.value; check(); });
    input.addEventListener('keydown', (e) => {
      if (e.key === 'Enter' && !e.ctrlKey && !e.metaKey && !e.altKey) {
        e.preventDefault();
        addItem(i + 1);
      }
    });
    const rm = document.createElement('button');
    rm.innerHTML = X;
    rm.setAttribute('aria-label', 'Remover item');
    rm.addEventListener('click', () => { items.splice(i, 1); renderItems(Math.min(i, items.length - 1)); });
    li.append(input, rm);
    return li;
  }));
  check();
  if (focus != null && focus >= 0) {
    const field = $('items').children[focus]?.querySelector('input');
    if (field) { field.focus(); field.closest('li').scrollIntoView({ block: 'nearest' }); }
  }
}
function addItem(at) {
  if (items.length >= 30) return;
  const i = at == null ? items.length : at;
  items.splice(i, 0, '');
  renderItems(i);
}
$('addItem').addEventListener('click', () => addItem());

async function saveNote() {
  if ($('save').disabled) return;
  $('save').disabled = true;
  $('sheet').classList.add('rolling');
  await new Promise((ok) => setTimeout(ok, 420));
  const r = await notes.create(kind, kind === 'lembrete' ? textMd() : '', items.filter((t) => t.trim())).catch(() => null);
  if (r && r.ok) return; // the window closes; the note is on the edge now
  $('sheet').classList.remove('rolling');
  if (r && r.full) { show('full'); return; }
  $('msg').textContent = (r && r.error) || 'Não deu para salvar.';
  check();
}
$('save').addEventListener('click', saveNote);

const close = () => notes.closeNew();
$('close').addEventListener('click', close);
$('ok').addEventListener('click', close);
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape') { e.preventDefault(); if (rich.linkOpen()) rich.closeLink(true); else close(); return; }
  if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
    e.preventDefault();
    saveNote();
  }
});

// the colour the note will get (the first one free), and the limit
notes.state().then((s) => {
  const used = (s.notes || []).map((n) => (n.color || '').toLowerCase());
  $('sheet').style.setProperty('--c', COLORS.find((c) => !used.includes(c.toLowerCase())) || COLORS[0]);
  show(s.full ? 'full' : kind);
}).catch(() => show(kind));
