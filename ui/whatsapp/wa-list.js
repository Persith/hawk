/* WhatsApp window (src/whatsapp): the left column: messages received, contacts, WhatsApp chats, keyboard selection. */
// ---- messages received (WhatsApp notifications still unread in the Windows notification center)
// Hawk saves none of them. A notification only names the chat (as saved on your phone), so it is
// matched to a Hawk contact by name ("Maria Silva" matches "Maria"), or by number when the chat has no name.
let inbox = [];
const norm = (s) => String(s || '').normalize('NFD').replace(/[̀-ͯ]/g, '').toLowerCase().replace(/\s+/g, ' ').trim();
function contactFor(title) {
  const t = norm(title);
  if (!t) return null;
  const digits = t.replace(/\D/g, '');
  return contacts.find((c) => {
    const n = norm(c.name);
    return n === t || t.startsWith(`${n} `) || n.startsWith(`${t} `) || (digits.length >= 8 && c.phone.endsWith(digits.slice(-8)));
  }) || null;
}
const hhmm = (ms) => new Date(ms).toLocaleTimeString('pt-BR', { hour: '2-digit', minute: '2-digit' });
const dismiss = (ids) => { if (ids.length) window.wa.dismiss(ids); };
// pending messages of the target (by chat title, or by the contact the title matches)
function messagesOfTarget(t) {
  if (!t) return [];
  return inbox.filter((m) => m.title === t.title || m.title === t.key || (t.contactId && contactFor(m.title) && contactFor(m.title).id === t.contactId));
}
// the suggestion of a target: an automatic one is filed under the chat's title
function sugKeyOf(t) {
  if (!t) return null;
  if (!t.key.startsWith('c:')) return t.key;
  const m = messagesOfTarget(t)[0];
  return m ? m.title : t.key;
}

// ---- the left column as one keyboard list: [{ key, kind: 'msg' | 'contact', item, button }]
let nav = [];
let sel = -1;
function select(i, scroll = true) {
  if (sel >= 0 && nav[sel]) nav[sel].button.classList.remove('sel');
  sel = nav.length ? Math.max(0, Math.min(nav.length - 1, i)) : -1;
  if (sel < 0) return;
  nav[sel].button.classList.add('sel');
  if (scroll) nav[sel].button.scrollIntoView({ block: 'nearest' });
}
const selectKey = (key) => { const i = nav.findIndex((n) => n.key === key); if (i >= 0) select(i); return i >= 0; };
function activate(i) {
  const n = nav[i];
  if (!n) return;
  if (n.kind === 'msg') replyTo(n.item);
  else if (n.kind === 'wa') openWa(n.item);
  else pick(n.item.id);
}
// the left column keeps the keyboard: nothing typed into a box
function focusList() {
  if (document.activeElement && document.activeElement !== document.body) document.activeElement.blur();
  $('side').focus({ preventScroll: true });
}

function render() {
  const keep = sel >= 0 && nav[sel] ? nav[sel].key : null;
  nav = [];
  // messages
  $('inbox').hidden = !inbox.length;
  $('inboxList').replaceChildren(...inbox.map((m) => {
    const li = el('li', 'row-item');
    const b = el('button', 'msg-item');
    b.tabIndex = -1;
    const top = el('span', 'msg-top');
    const who = el('b', '', m.title || 'WhatsApp');
    top.append(who, el('time', '', hhmm(m.time)));
    const s = sugs.find((x) => x.key === m.title);
    if (s && s.status !== 'error') {
      const mark = el('span', `msg-sug${s.status === 'loading' ? ' busy' : ''}`);
      mark.innerHTML = SPARK;
      mark.title = s.status === 'loading' ? 'O Claude está preparando uma resposta' : 'Resposta sugerida pronta';
      top.insertBefore(mark, top.lastChild);
    }
    b.append(top, el('span', 'msg-body', m.body));
    b.title = 'Responder (Enter)';
    b.addEventListener('click', () => replyTo(m));
    const x = el('button', 'row-btn del');
    x.tabIndex = -1;
    x.innerHTML = CROSS;
    x.title = 'Apagar sem responder (Delete)';
    x.addEventListener('click', () => dismiss([m.id]));
    li.append(b, x);
    nav.push({ key: `m${m.id}`, kind: 'msg', item: m, button: b });
    return li;
  }));
  // contacts
  const q = search.value.trim().toLowerCase();
  const digits = q.replace(/\D/g, '');
  const shown = contacts.filter((c) => !q || norm(c.name).includes(norm(q)) || (digits && c.phone.includes(digits)));
  $('contacts').replaceChildren(...shown.map((c) => {
    const li = el('li', 'row-item');
    const b = el('button', `contact${c.id === current ? ' on' : ''}`);
    b.tabIndex = -1;
    const av = el('span', 'avatar');
    paintAvatar(av, c.name);
    const txt = el('span', 'contact-text');
    const name = el('b', '', c.name);
    if (c.auto) {
      const mark = el('span', 'auto-mark');
      mark.innerHTML = SPARK;
      mark.title = 'Sugestão automática ligada';
      name.append(mark);
    }
    txt.append(name, el('small', '', prettyPhone(c.phone)));
    b.append(av, txt);
    b.addEventListener('click', () => pick(c.id));
    const star = el('button', `row-btn star${c.fav ? ' on' : ''}`);
    star.tabIndex = -1;
    star.innerHTML = STAR;
    star.title = c.fav ? 'Tirar dos favoritos (F)' : 'Favoritar: fica no topo da lista (F)';
    star.addEventListener('click', () => toggleFav(c));
    li.append(b, star);
    nav.push({ key: `c${c.id}`, kind: 'contact', item: c, button: b });
    return li;
  }));
  // then WhatsApp itself: what you typed in your address book (and groups), or your recent chats
  const waRows = whatsappRows(q, digits);
  if (waRows.length) {
    const head = el('li', 'list-head', q ? 'No WhatsApp' : 'Conversas recentes');
    $('contacts').append(head, ...waRows.map((w) => {
      const li = el('li', 'row-item');
      const b = el('button', `contact${target && target.jid === w.jid ? ' on' : ''}`);
      b.tabIndex = -1;
      const av = el('span', `avatar${w.isGroup ? ' group' : ''}`);
      paintAvatar(av, w.name);
      const txt = el('span', 'contact-text');
      txt.append(el('b', '', w.name), el('small', '', w.isGroup ? 'Grupo' : w.phone ? prettyPhone(w.phone) : 'WhatsApp'));
      b.append(av, txt);
      b.addEventListener('click', () => openWa(w));
      li.append(b);
      if (w.phone && !w.isGroup) {
        const star = el('button', 'row-btn star');
        star.tabIndex = -1;
        star.innerHTML = STAR;
        star.title = 'Salvar nos contatos do Hawk como favorito (F)';
        star.addEventListener('click', () => saveFromWhatsApp(w, true));
        li.append(star);
      }
      nav.push({ key: `w${w.jid}`, kind: 'wa', item: w, button: b });
      return li;
    }));
  }
  if (q && !shown.length && !waRows.length) $('emptyText').textContent = 'Nenhum contato encontrado.';
  else if (live()) $('emptyText').textContent = inbox.length ? 'Escolha uma mensagem para responder, ou busque qualquer contato do seu WhatsApp.' : 'Busque qualquer contato do seu WhatsApp, ou escolha uma conversa recente.';
  else if (!contacts.length) $('emptyText').textContent = inbox.length ? 'Escolha uma mensagem à esquerda para responder.' : 'Nenhum contato ainda. Clique em "Novo contato" para adicionar o primeiro.';
  else $('emptyText').textContent = 'Escolha um contato à esquerda.';
  sel = -1;
  if (!(keep && selectKey(keep)) && nav.length) select(0, false);
  renderReceived();
  renderSug();
}

// WhatsApp entries for the list: people already among Hawk's contacts (same number) show up only there
function whatsappRows(q, digits) {
  if (!dir || !live()) return [];
  const mine = new Set(contacts.map((c) => c.phone));
  const notMine = (w) => !(w.phone && mine.has(w.phone));
  if (!q) return dir.recent.filter(notMine).slice(0, 12);
  const nq = norm(q);
  const hit = (w) => norm(w.name).includes(nq) || (digits.length >= 3 && w.phone && w.phone.includes(digits));
  const seen = new Set();
  const out = [];
  // recent chats first (groups too), then the rest of the address book
  for (const w of [...dir.recent, ...dir.people]) {
    const id = w.phone || w.jid;
    if (seen.has(id) || !notMine(w) || !hit(w)) continue;
    seen.add(id);
    out.push(w);
    if (out.length >= 30) break;
  }
  return out;
}
function openWa(w) {
  const c = w.phone && contacts.find((x) => x.phone === w.phone);
  if (c) { pick(c.id); return; }
  openTarget({ key: `w:${w.jid}`, title: w.name, jid: w.jid, phone: w.phone, isGroup: w.isGroup });
}
// a WhatsApp contact into Hawk's list (to favourite it or turn on its automatic suggestion)
async function saveFromWhatsApp(w, fav) {
  const r = await window.wa.save({ name: w.name, phone: `+${w.phone}`, auto: false });
  contacts = await window.wa.list();
  const c = contacts.find((x) => x.phone === w.phone);
  if (!r.ok && !c) { setHint(r.error || 'Não consegui salvar.', 'error'); return; }
  if (fav && c && !c.fav) { await window.wa.setFav(c.id, true); contacts = await window.wa.list(); }
  render();
  if (c) selectKey(`c${c.id}`);
  return c;
}

async function toggleFav(c) {
  await window.wa.setFav(c.id, !c.fav);
  contacts = await window.wa.list();
  render();
  selectKey(`c${c.id}`);
}

// A message received -> its chat. With the bridge, any chat (also people who are not Hawk contacts, and
// groups) is answered straight in WhatsApp; without it, only Hawk contacts (by number).
async function replyTo(m) {
  if (live()) {
    const t = await window.wa.target(m.title);
    if (t) {
      openTarget({ key: m.title, title: t.title || m.title, jid: t.jid, phone: t.phone, isGroup: t.isGroup, contactId: t.contactId });
      return;
    }
  }
  const c = contactFor(m.title);
  if (c) { pick(c.id); return; }
  openForm(null, m.title);
}
// what this chat sent and is still pending (oldest first, like a chat)
function renderReceived() {
  const mine = messagesOfTarget(target).slice().reverse();
  // WhatsApp already gave this chat's messages (photos and audio included): those show instead
  $('cReceived').hidden = !mine.length || $('paneCompose').hidden || lastHasItems();
  $('cReceived').replaceChildren(...mine.map((m) => {
    const li = el('li');
    li.append(linkify(m.body), el('time', '', hhmm(m.time)));
    return li;
  }));
  renderLast();
}
