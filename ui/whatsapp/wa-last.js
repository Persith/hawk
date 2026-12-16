/* WhatsApp window (src/whatsapp): what the picked chat sent you last (bursts, stickers, photos, audio), panes, loading the list. */
// ---- what the picked chat sent you last: the newest message, plus the ones right before it with no
// reply of yours in between. Read from WhatsApp itself (background bridge), so stickers, photos and
// audio show as they are (their files are fetched after the text). Without the bridge, pending messages
// show as the Windows notification text (renderReceived).
// A spinner only shows if WhatsApp takes a moment to answer, so a quick read never flickers.
let last = null; // { key, status: 'wait' | 'loading' | 'ready', items: [{ id, text, caption, t, media, seconds }] }
const medias = new Map(); // message id -> data: URL | null (failed), while the window is open
let lastSeq = 0;
async function loadLast(t) {
  const seq = ++lastSeq;
  if (!t || !live() || (!t.jid && !t.phone)) { last = null; renderLast(); renderReceived(); return; }
  // reloading the same chat (a new message came in): keep what shows until the new read is back
  const keep = last && last.key === t.key && last.status === 'ready';
  let spin = null;
  if (!keep) {
    last = { key: t.key, status: 'wait' };
    renderLast();
    spin = setTimeout(() => { if (seq === lastSeq && last && last.status === 'wait') { last.status = 'loading'; renderLast(); } }, 180);
  }
  const r = await window.wa.lastReceived({ jid: t.jid, phone: t.phone });
  clearTimeout(spin);
  if (seq !== lastSeq) return; // another chat was picked meanwhile
  last = r && r.found ? { key: t.key, status: 'ready', items: Array.isArray(r.items) ? r.items : [] } : null;
  renderReceived(); // also renders the last messages
  if (!last) return;
  for (const m of last.items) {
    if (!m.media || medias.has(m.id)) continue;
    const url = await window.wa.media(m.id);
    medias.set(m.id, url || null);
    if (last && last.key === t.key) renderLast();
  }
}
// a new message for the open chat: read it again from WhatsApp (shortly, so it is already in memory there)
let lastReload = null;
function reloadLastSoon() {
  clearTimeout(lastReload);
  lastReload = setTimeout(() => { if (target && live() && !$('paneCompose').hidden) loadLast(target); }, 700);
}
const lastHasItems = () => !!(last && target && last.key === target.key && last.status === 'ready' && last.items.length);

// ---- a photo, full size over the window (click or Esc closes)
function openPhoto(url) {
  const box = $('lightbox');
  $('lightboxImg').src = url;
  box.hidden = false;
}
function closePhoto() {
  $('lightbox').hidden = true;
  $('lightboxImg').removeAttribute('src');
}
$('lightbox').addEventListener('click', closePhoto);
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && !$('lightbox').hidden) { e.preventDefault(); e.stopImmediatePropagation(); closePhoto(); }
}, true);

const secs = (s) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`;
const LABEL = { sticker: 'figurinha', image: 'foto', ptt: 'áudio', audio: 'áudio' };
// one message: text, or its sticker / photo / audio (a box while the file loads; the label when it fails)
function lastItem(m) {
  const url = medias.get(m.id);
  const failed = m.media && medias.has(m.id) && !url;
  const kind = failed ? '' : m.media;
  const li = el('li', `last-text${kind ? ` media ${kind}` : ''}`);
  if (kind === 'sticker') {
    if (url) { const img = el('img'); img.src = url; img.alt = 'Figurinha'; li.append(img); }
    else li.append(el('span', 'sticker-wait'));
  } else if (kind === 'image') {
    const body = el('div', 'media-body');
    if (url) {
      const img = el('img', 'photo');
      img.src = url;
      img.alt = 'Foto';
      img.title = 'Clique para ampliar';
      img.addEventListener('click', () => openPhoto(url));
      body.append(img);
    } else body.append(el('span', 'media-wait photo-wait', 'Carregando foto…'));
    if (m.caption) body.append(linkify(m.caption));
    li.append(body);
  } else if (kind === 'ptt' || kind === 'audio') {
    if (url) {
      const a = el('audio');
      a.controls = true;
      a.preload = 'metadata';
      a.src = url;
      li.append(a);
    } else li.append(el('span', 'media-wait audio-wait', `Carregando áudio${m.seconds ? ` (${secs(m.seconds)})` : ''}…`));
  } else li.append(m.text ? linkify(m.text) : el('span', '', `[${LABEL[m.media] || 'mensagem'}]`));
  if (m.t) li.append(el('time', '', when(m.t * 1000)));
  return li;
}
const when = (ms) => {
  const d = new Date(ms);
  return d.toDateString() === new Date().toDateString() ? hhmm(ms)
    : `${d.toLocaleDateString('pt-BR', { day: '2-digit', month: '2-digit' })} ${hhmm(ms)}`;
};
function renderLast() {
  const box = $('cLast');
  // with messages pending, only once WhatsApp answered with them (until then the notification text shows)
  const show = !!(last && target && last.key === target.key && last.status !== 'wait' && !$('paneCompose').hidden
    && (!messagesOfTarget(target).length || lastHasItems()));
  box.hidden = !show;
  if (!show) return;
  const items = last.status === 'ready' ? last.items : [];
  box.className = `last ${last.status}${last.status === 'ready' && !items.length ? ' none' : ''}`;
  $('cLastLabel').textContent = items.length > 1 ? `Últimas ${items.length} mensagens recebidas` : 'Última mensagem recebida';
  const list = $('cLastList');
  if (last.status === 'loading') { list.replaceChildren(el('li', 'last-text', 'Carregando…')); return; }
  if (!items.length) { list.replaceChildren(el('li', 'last-text', 'Nenhuma mensagem recebida recentemente.')); return; }
  const atBottom = list.scrollHeight - list.scrollTop - list.clientHeight < 8;
  // an <audio> being played survives a re-render (another file finished loading, a new message came in)
  const playing = [...list.querySelectorAll('audio')].find((a) => !a.paused);
  list.replaceChildren(...items.map((m) => {
    const li = lastItem(m);
    const a = playing && medias.get(m.id) === playing.src && li.querySelector('audio');
    if (a) a.replaceWith(playing);
    return li;
  }));
  if (atBottom || !list.dataset.key || list.dataset.key !== last.key) list.scrollTop = list.scrollHeight;
  list.dataset.key = last.key;
}

window.wa.onInbox((box) => {
  inbox = box && Array.isArray(box.items) ? box.items : [];
  render();
  if (target && messagesOfTarget(target).length) reloadLastSoon(); // new message in the open chat
});
$('clearInbox').addEventListener('click', () => dismiss(inbox.map((m) => m.id)));

function show(pane) {
  ['paneEmpty', 'paneForm', 'paneCompose'].forEach((id) => { $(id).hidden = id !== pane; });
}

async function load(pickId) {
  contacts = await window.wa.list();
  if (pickId) current = pickId;
  if (current && !contacts.some((c) => c.id === current)) current = null;
  render();
  if (current) pick(current);
  else if (!target) show('paneEmpty');
}
