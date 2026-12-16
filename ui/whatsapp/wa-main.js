/* WhatsApp window (src/whatsapp): add / edit contacts, search, spelling, keyboard and start-up. Loaded last. */
// ---- add / edit
// fromChat: name of a chat that wrote to you but is not a Hawk contact yet (its number is not in the notification)
// prefill: { name, phone } of a WhatsApp contact being saved into Hawk
function openForm(c, fromChat, prefill) {
  editing = c ? c.id : null;
  $('formTitle').textContent = c ? 'Editar contato' : prefill ? 'Salvar nos contatos do Hawk' : 'Novo contato';
  $('fName').value = c ? c.name : prefill ? prefill.name : (fromChat || '');
  $('fPhone').value = c ? prettyPhone(c.phone) : prefill ? prettyPhone(prefill.phone) : '';
  $('fAuto').checked = !!(c && c.auto);
  $('fError').textContent = '';
  $('fDelete').hidden = !c;
  $('fNote').hidden = !fromChat;
  $('fNote').textContent = fromChat ? `"${fromChat}" ainda não está nos contatos do Hawk. A notificação não traz o número: digite-o uma vez para responder por aqui.` : '';
  show('paneForm');
  renderSug();
  (fromChat ? $('fPhone') : $('fName')).focus();
}
function closeForm() {
  editing = null;
  if (target) openTarget(target);
  else { show('paneEmpty'); focusList(); }
}
$('add').addEventListener('click', () => openForm(null));
$('cEdit').addEventListener('click', () => openForm(contacts.find((x) => x.id === current)));
$('cSave').addEventListener('click', () => { if (target && target.phone) openForm(null, null, { name: target.title, phone: target.phone }); });
$('fCancel').addEventListener('click', closeForm);
$('paneForm').addEventListener('submit', async (e) => {
  e.preventDefault();
  const before = new Set(contacts.map((c) => c.id));
  const r = await window.wa.save({ id: editing, name: $('fName').value, phone: $('fPhone').value, auto: $('fAuto').checked });
  if (!r.ok) { $('fError').textContent = r.error || 'Não consegui salvar.'; return; }
  const wasEditing = editing;
  editing = null;
  contacts = await window.wa.list();
  // a new contact is picked right away, ready to write to
  const added = contacts.find((c) => !before.has(c.id));
  target = null;
  await load(wasEditing || (added && added.id));
});
// two clicks to delete: the first one asks
let confirmDelete = false;
$('fDelete').addEventListener('click', async () => {
  if (!confirmDelete) {
    confirmDelete = true;
    $('fDelete').textContent = 'Clique de novo para excluir';
    setTimeout(() => { confirmDelete = false; $('fDelete').textContent = 'Excluir'; }, 3000);
    return;
  }
  confirmDelete = false;
  $('fDelete').textContent = 'Excluir';
  const id = editing;
  editing = null;
  drafts.delete(`c:${id}`);
  await window.wa.remove(id);
  if (current === id) { current = null; target = null; }
  await load();
  focusList();
});

// ---- search: filters the contacts; the selection jumps to the first one found
// contacts of Hawk and of WhatsApp count alike here (messages received are not search results)
search.addEventListener('input', () => {
  render();
  const first = nav.findIndex((n) => n.kind !== 'msg');
  if (first >= 0) select(first);
});
search.addEventListener('keydown', (e) => {
  const contactsShown = nav.filter((n) => n.kind !== 'msg');
  if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); select(sel + (e.key === 'ArrowDown' ? 1 : -1)); return; }
  if (e.key !== 'Enter') return;
  e.preventDefault();
  if (!contactsShown.length) return;
  // one contact found: open it. Several: choose with W / S.
  const onContact = nav[sel] && nav[sel].kind !== 'msg';
  if (contactsShown.length === 1) { activate(nav.indexOf(contactsShown[0])); return; }
  if (!onContact) select(nav.indexOf(contactsShown[0]));
  focusList();
});

// spelling in the message box: click a misspelled word -> suggestions (src/shared/spell.js)
const spell = attachSpelling(msg, window.wa);

$('close').addEventListener('click', () => window.wa.close());
document.addEventListener('keydown', (e) => {
  const t = e.target;
  const inMsg = t === msg;
  const inSearch = t === search;
  const inForm = !$('paneForm').hidden && $('paneForm').contains(t);
  if (menuOpen()) {
    const items = [...$('styleMenu').querySelectorAll('.menu-item')];
    const i = items.indexOf(document.activeElement);
    if (e.key === 'Escape') { e.preventDefault(); const k = menuFor; closeMenu(); (k === 'rewrite' ? msg : $('sugStyleBtn')).focus(); return; }
    if (e.key === 'ArrowDown' || e.key.toLowerCase() === 's') { e.preventDefault(); (items[i + 1] || items[0]).focus(); return; }
    if (e.key === 'ArrowUp' || e.key.toLowerCase() === 'w') { e.preventDefault(); (items[i - 1] || items[items.length - 1]).focus(); return; }
    return; // Enter clicks the focused item
  }
  if (e.key === 'Escape') {
    e.preventDefault();
    if (spell.isOpen()) { spell.hide(); return; }               // suggestions first
    if (!$('paneForm').hidden) { closeForm(); return; }         // then the contact form
    if (inMsg || $('paneCompose').contains(t)) {                // writing -> back to the list
      const m = messagesOfTarget(target)[0];
      if (!(target && target.contactId && selectKey(`c${target.contactId}`)) && m) selectKey(`m${m.id}`);
      focusList();
      return;
    }
    if (inSearch && search.value) { search.value = ''; search.dispatchEvent(new Event('input')); return; }
    window.wa.close();
    return;
  }
  if (inMsg) {
    if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) { e.preventDefault(); sendNow(); return; }
    if (e.key === 'Tab' && !e.shiftKey && !msg.value.trim()) {
      const s = currentSug();
      if (s && s.status === 'ready') { e.preventDefault(); putText(s.text); }
    }
    return;
  }
  if (inSearch || inForm || e.ctrlKey || e.altKey || e.metaKey) return;
  if (t && t.closest && t.closest('button') && e.key === 'Enter') return; // a focused button handles its Enter
  // the list has the keyboard
  const k = e.key.toLowerCase();
  if (k === 'w' || e.key === 'ArrowUp') { e.preventDefault(); select(sel - 1); return; }
  if (k === 's' || e.key === 'ArrowDown') { e.preventDefault(); select(sel + 1); return; }
  if (e.key === 'Enter') { e.preventDefault(); activate(sel); return; }
  const n = nav[sel];
  if ((e.key === 'Delete' || e.key === 'Backspace') && n && n.kind === 'msg') {
    e.preventDefault();
    dismiss([n.item.id]);
    return;
  }
  if (k === 'f' && n && n.kind === 'contact') { e.preventDefault(); toggleFav(n.item); return; }
  if (k === 'f' && n && n.kind === 'wa' && n.item.phone && !n.item.isGroup) { e.preventDefault(); saveFromWhatsApp(n.item, true); return; }
  // any other letter or digit starts a search
  if (e.key.length === 1 && /\S/.test(e.key)) {
    e.preventDefault();
    search.focus();
    search.value += e.key;
    search.dispatchEvent(new Event('input'));
  }
});

// Ctrl+Alt+T while a message waits: straight into the newest one's chat, with its suggestion
const replyNewest = () => { if (inbox.length) replyTo(inbox[0]); };
window.wa.onReplyNewest(replyNewest);

(async () => {
  styles = (await window.wa.styles()) || [];
  sugs = (await window.wa.suggestions()) || [];
  await load();
  bridge = (await window.wa.bridge()) || { state: 'off' };
  setBridge(bridge);
  if (live()) await loadDirectory();
  const box = await window.wa.inbox();
  inbox = box && Array.isArray(box.items) ? box.items : [];
  render();
  if (inbox.length && new URLSearchParams(location.search).get('reply') === '1') { replyNewest(); return; }
  if (inbox.length) { select(0); focusList(); return; }           // pending messages: pick one with W / S
  if (!contacts.length && !live()) { openForm(null); return; }    // nobody yet (and no WhatsApp contacts): the form
  search.focus();                                                 // otherwise: type a name
  const first = nav.findIndex((n) => n.kind !== 'msg');
  if (first >= 0) select(first);
})();
