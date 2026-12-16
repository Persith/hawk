/* Hawk panel (src/renderer): WhatsApp card and tab on the panel (messages waiting, contacts, the bridge state). */
// ---------------------------------------------------------------- WhatsApp card / tab
// Both open the WhatsApp window (contacts + message); the panel closes as that window takes the focus.
document.querySelectorAll('[data-wa]').forEach((el) => el.addEventListener('click', () => api.openWhatsApp()));
// Messages received (WhatsApp notifications still in the Windows notification center) take over the card:
// the count and the newest one; a green dot on the closed notch says there is something to read.
let waContactsText = 'nenhum contato ainda';
let waItems = [];
function renderWa() {
  const n = waItems.length;
  const last = waItems[0];
  $('waTile').classList.toggle('has-msgs', n > 0);
  $('waCount').textContent = n > 9 ? '9+' : String(n);
  $('waBig').textContent = n ? `${n} ${n === 1 ? 'nova' : 'novas'}` : 'Escrever';
  $('waSub').textContent = last ? [last.title, last.body.split('\n')[0]].filter(Boolean).join(': ')
    : waBroken ? 'Envio pausado: o WhatsApp mudou' : waContactsText;
  $('island').classList.toggle('wa-msgs', n > 0);
  $('waTile').title = n ? waItems.slice(0, 5).map((m) => `${m.title}: ${m.body}`).join('\n') : '';
  renderHome();
}
api.onWaContacts((n) => {
  waContactsText = n ? `${n} ${n === 1 ? 'contato' : 'contatos'}` : 'nenhum contato ainda';
  renderWa();
});
api.onWaInbox((box) => {
  waItems = box && Array.isArray(box.items) ? box.items : [];
  renderWa();
});
// background sending paused because WhatsApp changed inside (src/wa-bridge.js)
let waBroken = false;
api.onWaBridge((s) => { waBroken = !!(s && s.state === 'broken'); renderWa(); });
// clicking anywhere outside the island activates another window: close (also in keyboard mode,
// where only the mouse leaving the island is ignored)
window.addEventListener('blur', () => { if (!drag && !pickingColor) setExpanded(false); });
