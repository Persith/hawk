/* Hawk panel (src/renderer): the notes put away on the Hawk ("Guardar no Hawk", src-tauri/src/notes.rs). A pinned note is a tiny strip a bit shorter than the notch, in its colour, overlapping the others, held on
   the notch's left side by a red pin lying flat (head outside on the left, needle into the notch's edge) (outside the notch: the island clips what is inside it). One pinned: a click and the pin jumps, the note
   goes back to the screen's right edge. More than one: a click opens the window to pick one, or all. */
(() => {
  const box = $('notePins');
  let pinned = [];
  let shown = new Set();

  // beside the notch, outside its left edge, as tall as it (at the bottom edge, the same, from below)
  function place() {
    if (!pinned.length) return;
    const r = island.getBoundingClientRect();
    let leftEdge = r.left;
    if (document.body.classList.contains('clock-mode') && island.classList.contains('collapsed')) {
      island.querySelectorAll('.notch-icon').forEach((ic) => {
        if (parseFloat(getComputedStyle(ic).opacity) < 0.05) return;
        leftEdge = Math.min(leftEdge, ic.getBoundingClientRect().left);
      });
    }
    const w = box.getBoundingClientRect().width;
    box.style.left = `${Math.round(leftEdge - w - 1)}px`;
    // the needle goes from the head, across the papers, 4px into the notch's left edge
    box.style.setProperty('--needle', `${Math.max(8, Math.round(w - 7 + 1 + 4))}px`);
    box.style.top = `${Math.round(document.body.dataset.edge === 'bottom' ? r.bottom - box.offsetHeight : r.top)}px`;
  }
  if (window.ResizeObserver) new ResizeObserver(place).observe(island);
  window.addEventListener('resize', place);
  if (window.MutationObserver) {
    new MutationObserver(place).observe(island, { attributes: true, attributeFilter: ['class', 'data-cc', 'data-claude'] });
    new MutationObserver(place).observe(document.body, { attributes: true, attributeFilter: ['class', 'data-edge'] });
  }
  setInterval(place, 250);

  function render(list) {
    pinned = (list || []).filter((n) => n.place === 'pinned');
    const ids = new Set(pinned.map((n) => n.id));
    box.replaceChildren(...pinned.map((n, i) => {
      const p = document.createElement('span');
      p.className = `pin-paper${shown.has(n.id) ? '' : ' arriving'}`;
      p.style.setProperty('--c', n.color);
      p.style.setProperty('--i', i % 4); // the tilt repeats past 4
      p.title = n.kind === 'todo' ? 'A Fazer guardado' : 'Lembrete guardado';
      return p;
    }));
    if (pinned.length) {
      const pin = document.createElement('i');
      pin.className = `pin${[...ids].some((id) => !shown.has(id)) ? ' dropping' : ''}`;
      box.append(pin);
    }
    shown = ids;
    box.title = pinned.length > 1 ? `${pinned.length} notas guardadas: clique para escolher` : pinned.length ? 'Nota guardada: clique para voltar à borda da tela' : '';
    box.hidden = !pinned.length;
    requestAnimationFrame(place);
  }

  box.addEventListener('click', (e) => {
    e.stopPropagation();
    if (!pinned.length) return;
    if (pinned.length > 1) { api.notesPick(); return; }
    // one: the pin jumps off, the paper lets go, the note goes back to the edge
    box.classList.add('releasing');
    const id = pinned[0].id;
    setTimeout(() => { box.classList.remove('releasing'); api.notesUnpin([id]); }, 420);
  });

  let notesFull = false;
  let notesBackTo = null;

  function syncNotesPicker() {
    const kindsEl = $('notesKinds');
    const fullEl = $('notesFullNotice');
    if (kindsEl) kindsEl.hidden = notesFull;
    if (fullEl) fullEl.hidden = !notesFull;
  }

  function pickKind(kind) {
    if (notesFull) { syncNotesPicker(); return; }
    setExpanded(false);
    setTimeout(() => api.notesNew(kind), 220);
  }

  function openNotesView() {
    if (typeof isServiceOn === 'function' && !isServiceOn('notes')) return;
    notesBackTo = expanded && view !== 'notes' ? view : null;
    pinned = true;
    syncNotesPicker();
    setView('notes');
    if (!expanded) setExpanded(true);
    if (api.focus) api.focus(true);
    api.notesState().then((s) => {
      notesFull = !!(s && (s.full || (Array.isArray(s.notes) && s.notes.length >= 8)));
      syncNotesPicker();
    }).catch(() => {});
  }
  window.openNotesView = openNotesView;
  window.openNotes = openNotesView;

  function closeNotesView() {
    if (notesBackTo && notesBackTo !== 'notes') {
      const target = notesBackTo;
      notesBackTo = null;
      setView(target);
      return;
    }
    setExpanded(false);
  }
  window.closeNotesView = closeNotesView;

  document.querySelectorAll('[data-note-kind]').forEach((b) => {
    b.addEventListener('click', (e) => {
      e.stopPropagation();
      pickKind(b.dataset.noteKind);
    });
  });
  if ($('notesFullBack')) {
    $('notesFullBack').addEventListener('click', (e) => {
      e.stopPropagation();
      closeNotesView();
    });
  }

  document.addEventListener('keydown', (e) => {
    if (!expanded || view !== 'notes') return;
    if (e.target && e.target.closest && e.target.closest('input, textarea')) return;
    if (e.ctrlKey || e.altKey || e.metaKey) return;
    const k = e.key.toLowerCase();
    if (k === 'n') { e.preventDefault(); pickKind('lembrete'); }
    else if (k === 'm') { e.preventDefault(); pickKind('todo'); }
  });

  api.notesState().then((s) => {
    notesFull = !!(s && (s.full || (Array.isArray(s.notes) && s.notes.length >= 8)));
    shown = new Set((s.notes || []).filter((n) => n.place === 'pinned').map((n) => n.id));
    render(s.notes);
    syncNotesPicker();
  }).catch(() => {});
  api.onNotes((list) => {
    notesFull = Array.isArray(list) && list.length >= 8;
    render(list);
    syncNotesPicker();
  });
  if (api.onNotesShow) {
    api.onNotesShow(() => {
      if (expanded && view === 'notes') setExpanded(false);
      else openNotesView();
    });
  }
})();
