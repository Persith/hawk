/* Hawk · the notes pinned on the Hawk, when there is more than one: pick one to bring back to the right edge,
   or "Restaurar todas" (src-tauri/src/notes.rs closes this window once they are back) */
const $ = (id) => document.getElementById(id);
let pinned = [];

function render() {
  $('cards').replaceChildren(...pinned.map((n) => {
    const b = document.createElement('button');
    b.className = 'card';
    b.style.setProperty('--nc', n.color);
    const t = document.createElement('b');
    t.textContent = n.kind === 'todo' ? 'A Fazer' : 'Lembrete';
    const s = document.createElement('span');
    s.textContent = n.kind === 'todo'
      ? n.items.map((i) => `${i.done ? '✓' : '·'} ${i.t}`).join('\n')
      : (window.noteFormat ? window.noteFormat.toPlain(n.text) : (n.text || ''));
    b.append(t, s);
    b.addEventListener('click', () => notes.unpin([n.id]));
    return b;
  }));
  if (!pinned.length) notes.closePick();
}
const load = (list) => { pinned = (list || []).filter((n) => n.place === 'pinned'); render(); };
notes.state().then((s) => load(s.notes));
notes.onNotes(load);
$('all').addEventListener('click', () => notes.unpin(pinned.map((n) => n.id)));
$('close').addEventListener('click', () => notes.closePick());
document.addEventListener('keydown', (e) => { if (e.key === 'Escape') { e.preventDefault(); notes.closePick(); } });
