/* WhatsApp window (src/whatsapp): writing and sending to the picked chat. */
// ---- compose
function pick(id) {
  const c = contacts.find((x) => x.id === id);
  if (!c) { show('paneEmpty'); return; }
  openTarget({ key: `c:${c.id}`, title: c.name, phone: c.phone, contactId: c.id });
}
function openTarget(t) {
  if (target) drafts.set(target.key, msg.value);
  target = t;
  current = t.contactId || null;
  paintAvatar($('cAvatar'), t.title);
  $('cName').textContent = t.title;
  $('cPhone').textContent = t.isGroup ? 'Grupo' : t.phone ? prettyPhone(t.phone) : '';
  $('cEdit').hidden = !t.contactId;
  $('cSave').hidden = !!t.contactId || !t.phone || !!t.isGroup;
  msg.value = drafts.get(t.key) || '';
  render();
  if (t.contactId) selectKey(`c${t.contactId}`);
  show('paneCompose');
  if (!last || last.key !== t.key) loadLast(t);
  renderReceived();
  renderSug();
  setHint();
  msg.focus();
}
function setHint(text, kind) {
  const s = currentSug();
  const tab = !msg.value.trim() && s && s.status === 'ready' ? ' · Tab usa a sugestão' : '';
  $('hint').textContent = text || `${live() ? 'Ctrl+Enter envia' : 'Ctrl+Enter abre no WhatsApp'}${tab} · Esc volta`;
  $('hint').className = `hint${kind ? ` ${kind}` : ''}`;
  const canSend = live() || (target && target.phone && !target.isGroup);
  $('open').textContent = live() ? 'Enviar' : 'Abrir no WhatsApp';
  $('open').disabled = !msg.value.trim() || !canSend || sending;
  $('aiBtn').disabled = !msg.value.trim() || rewriting;
}
msg.addEventListener('input', () => setHint());

// replaces the box's text keeping Ctrl+Z (execCommand goes through the editing undo stack)
function putText(text) {
  msg.focus();
  msg.select();
  if (!document.execCommand('insertText', false, text)) msg.value = text;
  setHint();
}

let sending = false;
async function sendNow() {
  const text = msg.value.trim();
  if (!target || !text || sending) return;
  sending = true;
  setHint(live() ? 'Enviando…' : 'Abrindo o WhatsApp…');
  const t = target;
  const r = await window.wa.send({ jid: t.jid, phone: t.phone, contactId: t.contactId }, text);
  sending = false;
  if (!r || !r.ok) { setHint((r && r.error) || 'Não consegui enviar.', 'error'); return; }
  drafts.delete(t.key);
  msg.value = '';
  if (r.via === 'background') {
    // answered: this chat's messages are no longer pending (WhatsApp also marks them as read)
    dismiss(messagesOfTarget(t).map((m) => m.id));
    setHint('Enviada pelo WhatsApp ✓', 'ok');
  } else {
    setHint(r.via === 'app' ? 'Aberto no WhatsApp: confira e aperte Enter lá para enviar.' : 'Aberto no navegador (WhatsApp Web): confira e envie por lá.', 'ok');
  }
  setTimeout(() => window.wa.close(), 900);
}
$('open').addEventListener('click', sendNow);
