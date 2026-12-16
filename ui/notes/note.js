/* Hawk · a note on the right edge (src-tauri/src/notes.rs makes one window per note, exactly its size).
   Mini: a small paper with a pen ←; a click opens it, a drag moves it (to another place in the stack, or to
   another screen's right edge). Open: it fills its window, whose width and height Rust persists; the text or
   checklist scrolls past it. Bottom/left/bottom-left edges resize; double click edits; links open via Rust. */
const $ = (id) => document.getElementById(id);
if (!window.notes) {
  const demoKind = new URLSearchParams(location.search).get('kind') === 'todo' ? 'todo' : 'lembrete';
  window.notes = {
    get: async (nid) => ({ id: nid || 'demo', kind: demoKind, color: '#85A4E6', text: '# Título\nTexto com **negrito** e https://exemplo.com', items: [{ t: 'Ver https://exemplo.com', done: false }, { t: 'Item 2', done: false }] }),
    size: async () => 220,
    edit: async (_id, t, items) => ({ ok: true, note: { id: 'demo', kind: demoKind, color: '#85A4E6', text: t, items } }),
    update: () => {},
    pin: () => {},
    remove: () => {},
    drag: () => {},
    edge: () => {},
    edgeW: () => {},
    edgeBoth: () => {},
    openLink: () => {},
    onNotes: () => {},
  };
}
const id = new URLSearchParams(location.search).get('id');
let note = null;
let open = false;
let editing = false;
let draft = []; // the items while editing: { t, done }

const MAX_MD_LEN = 4000;
const CHECK = '<svg viewBox="0 0 24 24"><path class="ink" d="M4.6 5.4c4.8-.5 9.8-.4 14.6.2.4 4.4.3 8.9-.2 13.3-4.7.4-9.4.4-14.1-.1-.5-4.5-.6-8.9-.3-13.4z"/><path class="ink tick" d="M7.6 12.2c1.2 1.4 2.4 2.8 3.4 4.3 2.2-3.6 4.6-7.1 7.4-10.4"/></svg>';
const X = '<svg viewBox="0 0 24 24"><path class="ink" d="M6 6.5c4 3.6 8 7.6 12 11.2M17.6 6.2C13.4 9.8 9.8 13.6 6.3 17.8"/></svg>';

function sizeUp() {
  if (!open) { notes.size(id, 24, 30, false); return; }
  notes.size(id, 0, 0, true).then(scrollbars, scrollbars);
}

function scrollbars() {
  requestAnimationFrame(() => document.querySelectorAll('.content').forEach((c) => {
    c.classList.toggle('scrolls', !c.hidden && c.scrollHeight > c.clientHeight + 1);
  }));
}
if (window.ResizeObserver) new ResizeObserver(scrollbars).observe(document.body);

function setOpen(on) {
  open = on;
  if (!on && editing) stopEdit();
  document.body.classList.toggle('open', on);
  document.body.classList.toggle('mini', !on);
  $('allDone').hidden = true;
  $('confirm').hidden = true;
  $('tools').hidden = editing;
  sizeUp();
}

function render() {
  if (!note) return;
  document.body.style.setProperty('--c', note.color);
  const todo = note.kind === 'todo';
  $('kind').textContent = todo ? 'A Fazer' : 'Lembrete';

  const textEl = $('text');
  if (todo) {
    textEl.replaceChildren();
  } else {
    textEl.replaceChildren(window.noteFormat.toDom(note.text || '', { links: true }));
  }

  $('list').replaceChildren(...(todo ? note.items : []).map((it, i) => {
    const li = document.createElement('li');
    li.classList.toggle('done', !!it.done);
    const lab = document.createElement('label');
    const box = document.createElement('span');
    box.className = 'pen-check';
    const input = document.createElement('input');
    input.type = 'checkbox';
    input.checked = !!it.done;
    box.append(input);
    box.insertAdjacentHTML('beforeend', CHECK);
    const t = document.createElement('span');
    t.appendChild(window.noteFormat.toDom(it.t || '', { links: true, inlineOnly: true }));
    lab.append(box, t);
    li.append(lab);
    input.addEventListener('change', () => toggle(i, input.checked));
    return li;
  }));
}

// Clickable links in view mode (never toggle checkbox, never enter edit, never start drag)
$('content').addEventListener('pointerdown', (e) => {
  if (e.target.closest('a.note-link')) e.stopPropagation();
});
$('content').addEventListener('dblclick', (e) => {
  if (e.target.closest('a.note-link')) {
    e.preventDefault();
    e.stopPropagation();
  }
});
$('content').addEventListener('click', (e) => {
  const link = e.target.closest('a.note-link');
  if (!link) return;
  e.preventDefault();
  e.stopPropagation();
  const url = link.dataset.url || link.getAttribute('href') || '';
  if (url) notes.openLink(url);
});
// a middle / Ctrl click or a drag of the link would make WebView2 open it in a new window of its own
$('content').addEventListener('auxclick', (e) => { if (e.target.closest('a.note-link')) e.preventDefault(); });
$('content').addEventListener('dragstart', (e) => { if (e.target.closest('a.note-link')) e.preventDefault(); });

// a box ticked: saved at once; all of them ticked: delete it?
function toggle(i, done) {
  note.items[i].done = done;
  $('list').children[i].classList.toggle('done', done);
  notes.update(id, note.items.map((x) => !!x.done));
  const all = note.items.length > 0 && note.items.every((x) => x.done);
  $('allDone').hidden = !all;
  if (all) $('confirm').hidden = true;
  scrollbars();
}
$('doneNo').addEventListener('click', () => { $('allDone').hidden = true; scrollbars(); });
$('doneYes').addEventListener('click', () => { $('allDone').hidden = true; shatter(); });

// ---- Editar: WYSIWYG Lembrete or A Fazer items
function getEditorMarkdown() {
  return window.noteFormat.fromDom($('editText'));
}

function renderDraft() {
  $('editItems').replaceChildren(...draft.map((it, i) => {
    const li = document.createElement('li');
    const input = document.createElement('input');
    input.value = it.t;
    input.maxLength = 200;
    input.placeholder = 'Escreva o item…';
    input.addEventListener('input', () => { draft[i].t = input.value; checkEdit(); });
    input.addEventListener('keydown', (e) => {
      if (e.key === 'Enter' && !e.ctrlKey && !e.metaKey && !e.altKey) {
        e.preventDefault();
        addDraft(i + 1);
      }
    });
    const rm = document.createElement('button');
    rm.innerHTML = X;
    rm.setAttribute('aria-label', 'Remover item');
    rm.addEventListener('click', () => { draft.splice(i, 1); renderDraft(); scrollbars(); });
    li.append(input, rm);
    return li;
  }));
  checkEdit();
}

function checkEdit() {
  if (note.kind === 'todo') {
    const ok = draft.some((x) => x.t.trim());
    $('editSave').disabled = !ok;
    $('editMsg').textContent = ok ? '' : 'Deixe pelo menos 1 item';
    return;
  }
  const md = getEditorMarkdown();
  if (md.length > MAX_MD_LEN) {
    $('editSave').disabled = true;
    $('editMsg').textContent = 'Texto muito longo';
  } else if (!md.trim()) {
    $('editSave').disabled = true;
    $('editMsg').textContent = 'Escreva o lembrete';
  } else {
    $('editSave').disabled = false;
    $('editMsg').textContent = '';
  }
}

// the formatting bar (note-editor.js, shared with new.html)
const rich = window.noteEditor.mount({
  editor: $('editText'), bar: $('fmtBar'), linkBar: $('linkBar'), linkUrl: $('linkUrl'), linkOk: $('linkOk'), linkCancel: $('linkCancel'),
  isActive: () => editing && note && note.kind !== 'todo',
  onChange: () => { if (editing) { checkEdit(); scrollbars(); } },
  onMsg: (t) => { $('editMsg').textContent = t; },
});

function startEdit() {
  editing = true;
  const todo = note.kind === 'todo';
  $('fmtBar').hidden = todo;
  $('linkBar').hidden = true;
  $('editText').hidden = todo;
  $('editItems').hidden = !todo;
  $('editAdd').hidden = !todo;

  if (!todo) {
    $('editText').replaceChildren(window.noteFormat.toDom(note.text || '', { links: false }));
  }
  draft = (note.items || []).map((x) => ({ t: x.t, done: !!x.done }));
  renderDraft();

  $('content').hidden = true;
  $('editor').hidden = false;
  $('tools').hidden = true;
  $('editActions').hidden = false;
  $('allDone').hidden = true;
  $('confirm').hidden = true;
  scrollbars();
  setTimeout(() => {
    if (todo) {
      $('editItems').lastElementChild?.querySelector('input')?.focus();
    } else {
      const ed = $('editText');
      ed.focus();
      const range = document.createRange();
      range.selectNodeContents(ed);
      range.collapse(false);
      const sel = window.getSelection();
      sel.removeAllRanges();
      sel.addRange(range);
      rich.refresh();
    }
  }, 30);
}

function stopEdit() {
  editing = false;
  rich.reset();
  $('fmtBar').hidden = true;
  $('content').hidden = false;
  $('editor').hidden = true;
  $('tools').hidden = false;
  $('editActions').hidden = true;
  scrollbars();
}

// + (or Enter in an item): a new empty item, the cursor in it, scrolled into view
function addDraft(at) {
  if (draft.length >= 30) return;
  const i = at == null ? draft.length : at;
  draft.splice(i, 0, { t: '', done: false });
  renderDraft();
  const field = $('editItems').children[i]?.querySelector('input');
  if (field) { field.focus(); field.scrollIntoView({ block: 'nearest' }); }
  if (i === draft.length - 1) $('editor').scrollTop = $('editor').scrollHeight;
  scrollbars();
}
$('editAdd').addEventListener('click', () => addDraft());
$('editCancel').addEventListener('click', stopEdit);
$('editSave').addEventListener('click', async () => {
  if ($('editSave').disabled) return;
  $('editSave').disabled = true;
  const outText = note.kind === 'todo' ? '' : getEditorMarkdown();
  const r = await notes.edit(id, outText, draft.filter((x) => x.t.trim())).catch(() => null);
  if (r && r.ok) { note = r.note || note; render(); stopEdit(); return; }
  $('editMsg').textContent = (r && r.error) || 'Não deu para salvar.';
  checkEdit();
});

// ---- the buttons
$('min').addEventListener('click', () => setOpen(false));
$('edit').addEventListener('click', startEdit);
$('pin').addEventListener('click', () => {
  document.body.classList.add('pinning');
  setTimeout(() => notes.pin(id), 360);
});
$('del').addEventListener('click', () => { $('confirm').hidden = false; $('allDone').hidden = true; $('tools').hidden = true; scrollbars(); });
$('noDel').addEventListener('click', () => { $('confirm').hidden = true; $('tools').hidden = false; scrollbars(); });
$('yesDel').addEventListener('click', shatter);

function shatter() {
  const r = $('paper').getBoundingClientRect();
  const box = $('shards');
  const cols = 3, rows = Math.max(3, Math.min(6, Math.round(r.height / 70)));
  const cw = r.width / cols, ch = r.height / rows;
  const jit = (n) => (Math.random() - 0.5) * n;
  const pieces = [];
  for (let y = 0; y < rows; y++) {
    for (let x = 0; x < cols; x++) {
      const s = document.createElement('i');
      s.className = 'shard';
      Object.assign(s.style, { left: `${r.left + x * cw}px`, top: `${r.top + y * ch}px`, width: `${cw + 1}px`, height: `${ch + 1}px` });
      s.style.clipPath = `polygon(${Math.max(0, jit(18))}% ${Math.max(0, jit(18))}%, ${100 - Math.max(0, jit(18))}% ${Math.max(0, jit(14))}%, ${100 - Math.max(0, jit(14))}% ${100 - Math.max(0, jit(18))}%, ${Math.max(0, jit(16))}% ${100 - Math.max(0, jit(14))}%)`;
      const dx = (x - (cols - 1) / 2) * 14 + jit(16), dy = (y - (rows - 1) / 2) * 10 + 14 + jit(12);
      s.style.setProperty('--x', `${dx}px`);
      s.style.setProperty('--y', `${dy}px`);
      s.style.setProperty('--r', `${jit(60)}deg`);
      s.style.setProperty('--d', `${Math.random() * 0.12}s`);
      pieces.push(s);
    }
  }
  box.replaceChildren(...pieces);
  box.hidden = false;
  $('paper').style.visibility = 'hidden';
  setTimeout(() => notes.remove(id), 760);
}

let isWaylandBackend = false;
if (typeof notes.platform === 'function') {
  notes.platform().then((info) => {
    isWaylandBackend = !!(info && info.os === 'linux' && info.windowBackend === 'wayland');
  }).catch(() => {});
}

// ---- a press on the paper or the open note's top: a click (the paper opens) or a drag (it moves)
function dragFrom(el, onClick) {
  el.addEventListener('pointerdown', (e) => {
    const b = e.target.closest('button');
    if (e.button !== 0 || (b && b !== el)) return;
    const sx = e.screenX, sy = e.screenY;
    const cx0 = e.clientX, cy0 = e.clientY;
    let dragging = false;
    let pendingDy = 0;
    let raf = 0;
    el.setPointerCapture(e.pointerId);
    const move = (ev) => {
      const dist = isWaylandBackend ? Math.hypot(ev.clientX - cx0, ev.clientY - cy0) : Math.hypot(ev.screenX - sx, ev.screenY - sy);
      if (!dragging && dist > 5) {
        dragging = true;
        notes.drag(id, 'start');
        return;
      }
      if (dragging && isWaylandBackend) {
        pendingDy += ev.movementY || 0;
        if (!raf && pendingDy) {
          raf = requestAnimationFrame(() => {
            raf = 0;
            const dy = pendingDy;
            pendingDy = 0;
            if (dy) notes.drag(id, 'move', dy);
          });
        }
      }
    };
    const up = () => {
      if (raf) cancelAnimationFrame(raf);
      el.removeEventListener('pointermove', move);
      el.removeEventListener('pointerup', up);
      el.removeEventListener('pointercancel', up);
      el.removeEventListener('lostpointercapture', up);
      if (dragging) notes.drag(id, 'end'); else if (onClick) onClick();
    };
    el.addEventListener('pointermove', move);
    el.addEventListener('pointerup', up);
    el.addEventListener('pointercancel', up);
    el.addEventListener('lostpointercapture', up);
  });
}
dragFrom($('roll'), () => setOpen(true));
dragFrom($('grip'), null);

document.addEventListener('keydown', (e) => {
  if (!open) return;
  if (editing && (e.ctrlKey || e.metaKey) && e.key === 'Enter') {
    e.preventDefault();
    if (!$('editSave').disabled) $('editSave').click();
    return;
  }
  if (e.key !== 'Escape') return;
  if (editing && !$('linkBar').hidden) { rich.closeLink(true); return; }
  if (editing) stopEdit(); else setOpen(false);
});

// ---- an action's name: only after the mouse rests on its icon ~400 ms; kept inside the window
let tipTimer = 0;
const hideTip = () => { clearTimeout(tipTimer); $('tip').hidden = true; };
document.querySelectorAll('[data-tip]').forEach((b) => {
  const arm = () => {
    clearTimeout(tipTimer);
    $('tip').hidden = true;
    tipTimer = setTimeout(() => {
      const tip = $('tip');
      tip.textContent = b.dataset.tip;
      tip.hidden = false;
      const r = b.getBoundingClientRect(), t = tip.getBoundingClientRect();
      const x = Math.max(4, Math.min(innerWidth - t.width - 4, r.left + r.width / 2 - t.width / 2));
      const below = r.bottom + 4;
      tip.style.left = `${x}px`;
      tip.style.top = `${below + t.height <= innerHeight - 2 ? below : Math.max(2, r.top - t.height - 4)}px`;
    }, 400);
  };
  b.addEventListener('pointerenter', arm);
  b.addEventListener('pointermove', (e) => { if (e.movementX || e.movementY) arm(); });
  b.addEventListener('pointerleave', hideTip);
  b.addEventListener('pointerdown', hideTip);
});

// ---- resize handles (bottom = height, left = width, bottom-left = both)
function bindResizeHandle(el, cls, mode, startCall) {
  el.addEventListener('pointerdown', (e) => {
    if (e.button !== 0 || !open) return;
    e.preventDefault();
    document.body.classList.add(cls);
    if (!isWaylandBackend || typeof notes.edgeStep !== 'function') {
      startCall();
      const done = () => {
        document.body.classList.remove(cls);
        removeEventListener('pointerup', done, true);
      };
      addEventListener('pointerup', done, true);
      setTimeout(done, 15000);
      return;
    }

    const cx0 = e.clientX;
    const cy0 = e.clientY;
    const h0 = window.innerHeight;
    let lastW = window.innerWidth;
    let lastH = h0;
    let curW = lastW;
    let curH = lastH;
    let raf = 0;
    el.setPointerCapture(e.pointerId);

    const move = (ev) => {
      if (mode === 'w' || mode === 'both') curW = Math.round(window.innerWidth - ev.clientX + cx0);
      if (mode === 'h' || mode === 'both') curH = Math.round(h0 + (ev.clientY - cy0));
      if (!raf && (curW !== lastW || curH !== lastH)) {
        raf = requestAnimationFrame(() => {
          raf = 0;
          lastW = curW;
          lastH = curH;
          notes.edgeStep(id, mode, curW, curH, 'move').catch(() => {});
        });
      }
    };
    const done = () => {
      if (raf) cancelAnimationFrame(raf);
      document.body.classList.remove(cls);
      el.removeEventListener('pointermove', move);
      el.removeEventListener('pointerup', done);
      el.removeEventListener('pointercancel', done);
      el.removeEventListener('lostpointercapture', done);
      notes.edgeStep(id, mode, curW, curH, 'end').catch(() => {});
    };
    el.addEventListener('pointermove', move);
    el.addEventListener('pointerup', done);
    el.addEventListener('pointercancel', done);
    el.addEventListener('lostpointercapture', done);
  });
}
bindResizeHandle($('resize'), 'resizing', 'h', () => notes.edge(id));
bindResizeHandle($('resizeW'), 'resizing-w', 'w', () => notes.edgeW(id));
bindResizeHandle($('resizeBoth'), 'resizing-both', 'both', () => notes.edgeBoth(id));

// ---- a double click on the content: Editar (not on checkboxes or links)
$('content').addEventListener('dblclick', (e) => {
  if (!open || editing || e.target.closest('label, input, button, .pen-check, a.note-link')) return;
  window.getSelection()?.removeAllRanges();
  startEdit();
});

let shutAt = 0;
notes.get(id).then((n) => { note = n; shutAt = (n && n.shut) || 0; render(); setOpen(false); });
notes.onNotes((list) => {
  document.body.classList.remove('resizing', 'resizing-w', 'resizing-both');
  const n = (list || []).find((x) => x.id === id);
  if (n && n.shut && n.shut !== shutAt) { shutAt = n.shut; if (open) setOpen(false); }
  if (!n || editing) return;
  const was = JSON.stringify([note && note.items, note && note.text]);
  note = n;
  if (JSON.stringify([n.items, n.text]) !== was) { render(); scrollbars(); }
});
