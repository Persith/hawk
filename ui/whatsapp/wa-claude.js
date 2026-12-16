/* WhatsApp window (src/whatsapp): Claude's suggestion card, the style menu and rewriting your text. */
// ---- Claude: the suggestion card and the AI button
const currentSug = () => { const k = sugKeyOf(target); return k ? sugs.find((s) => s.key === k) : null; };
const styleLabel = (id) => (styles.find((s) => s.id === id) || { label: 'Natural' }).label;
function renderSug() {
  const s = target && !$('paneCompose').hidden ? currentSug() : null;
  $('sug').hidden = !s;
  // on demand: when there is something to answer (pending messages, or the chat history through the bridge)
  $('sugAsk').hidden = !!s || !target || $('paneCompose').hidden || !(messagesOfTarget(target).length || live());
  if (!s) return;
  $('sug').className = `sug ${s.status}`;
  $('sugStyle').textContent = styleLabel(s.style);
  $('sugUse').disabled = s.status !== 'ready';
  $('sugStyleBtn').disabled = s.status === 'loading';
  if (s.status === 'loading') $('sugText').textContent = s.text ? s.text : 'O Claude está lendo as últimas mensagens…';
  else if (s.status === 'error') $('sugText').textContent = `Não deu para sugerir: ${s.error}`;
  else $('sugText').textContent = s.text;
}
function askSuggestion(style) {
  if (!target) return;
  const key = sugKeyOf(target);
  window.wa.suggest({ key, title: key.startsWith('c:') ? target.title : key, jid: target.jid, phone: target.phone, style: style || 'natural' });
}
window.wa.onSuggestions((list) => {
  sugs = Array.isArray(list) ? list : [];
  render();
  setHint();
});
$('sugAsk').addEventListener('click', () => askSuggestion('natural'));
$('sugUse').addEventListener('click', () => { const s = currentSug(); if (s && s.status === 'ready') putText(s.text); });

// style menu, shared: "suggestion" generates the suggestion again; "rewrite" rewrites your text
let menuFor = null;
function openMenu(anchor, kind) {
  const menu = $('styleMenu');
  menuFor = kind;
  const s = currentSug();
  const list = kind === 'suggestion' ? styles.filter((x) => x.id !== 'corrigir') : styles.filter((x) => x.id !== 'natural');
  menu.replaceChildren(el('p', 'menu-title', kind === 'suggestion' ? 'Gerar a sugestão de novo:' : 'Reescrever o seu texto:'),
    ...list.map((x) => {
      const b = el('button', `menu-item${kind === 'suggestion' && s && s.style === x.id ? ' on' : ''}`, x.label);
      b.setAttribute('role', 'menuitem');
      b.addEventListener('click', () => { closeMenu(); kind === 'suggestion' ? askSuggestion(x.id) : rewriteMine(x.id); });
      return b;
    }));
  menu.hidden = false;
  const r = anchor.getBoundingClientRect();
  const h = menu.offsetHeight;
  menu.style.left = `${Math.max(8, Math.min(innerWidth - menu.offsetWidth - 8, r.right - menu.offsetWidth))}px`;
  menu.style.top = `${r.top - h - 6 > 8 ? r.top - h - 6 : r.bottom + 6}px`;
  const first = menu.querySelector('.menu-item');
  if (first) first.focus();
}
function closeMenu() { $('styleMenu').hidden = true; menuFor = null; }
const menuOpen = () => !$('styleMenu').hidden;
$('sugStyleBtn').addEventListener('click', (e) => { e.stopPropagation(); openMenu($('sugStyleBtn'), 'suggestion'); });
$('aiBtn').addEventListener('click', (e) => { e.stopPropagation(); if (!$('aiBtn').disabled) openMenu($('aiBtn'), 'rewrite'); });
document.addEventListener('mousedown', (e) => { if (menuOpen() && !$('styleMenu').contains(e.target)) closeMenu(); });

let rewriting = false;
async function rewriteMine(style) {
  const text = msg.value.trim();
  if (!text || !target) return;
  rewriting = true;
  $('aiBtn').classList.add('busy');
  setHint(`Reescrevendo (${styleLabel(style).toLowerCase()})…`);
  const key = sugKeyOf(target);
  const r = await window.wa.rewrite({ text, style, jid: target.jid, phone: target.phone, title: key && !key.startsWith('c:') ? key : target.title });
  rewriting = false;
  $('aiBtn').classList.remove('busy');
  if (!r || !r.ok) { setHint((r && r.error) || 'Não consegui reescrever.', 'error'); return; }
  if (msg.value.trim() !== text) { setHint('Você mudou o texto enquanto o Claude reescrevia; nada foi trocado.', 'error'); return; }
  putText(r.text);
  setHint('Reescrito pelo Claude · Ctrl+Z desfaz', 'ok');
}
