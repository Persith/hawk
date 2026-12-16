/* WhatsApp window: messages received and contacts on the left, the conversation on the right.

   Sending: with the background bridge (src/wa-bridge.js) Hawk sends through WhatsApp Desktop without
   opening it; without it, "Abrir no WhatsApp" opens the chat with the text typed in and you press Enter there.
   Claude: a suggestion card (made automatically for chosen contacts, or on demand) with "Estilo" to generate
   it again in another style, and the AI button next to Enviar that rewrites your own text. Nothing is spent
   on Claude unless a suggestion is due or you click.

   Keyboard: the left column is one list (messages received first, then contacts) with a selection.
     W / S (or the arrows) move it, Enter opens it, Delete deletes a message, F (un)favourites a contact.
     Typing any other letter goes to the search box. In the search box the arrows move the selection and
     Enter opens the only result, or (several results) leaves the box with the first one selected for W / S.
     In the message box: Ctrl+Enter sends, Tab (box empty) uses the suggestion.
     Esc: menu / suggestions -> compose -> back to the list; list -> closes. */

/* WhatsApp window (src/whatsapp): shared state and helpers (phone format, avatars, links, icons). */
const $ = (id) => document.getElementById(id);
const msg = $('msg');
const search = $('search');
let contacts = [];
let current = null; // Hawk contact shown in the compose pane (highlighted in the list), if any
// who the compose pane writes to: { key, title, contactId?, jid?, phone?, isGroup? }
//   key 'c:<id>' for a Hawk contact; for a chat from a message received, the chat's title
let target = null;
let editing = null; // contact being edited in the form (null = new)
const drafts = new Map(); // target key -> unsent text, while the window is open
let bridge = { state: 'off' };
let sugs = [];
let styles = [];
// WhatsApp's own address book + recent chats (live, through the bridge; never saved by Hawk)
let dir = null;
async function loadDirectory(fresh) {
  if (!live()) { dir = null; return; }
  dir = await window.wa.directory(fresh);
  render();
}

// "5511987654321" -> "+55 (11) 98765-4321"; other countries: "+" and the digits
function prettyPhone(p) {
  const m = /^55(\d{2})(\d{4,5})(\d{4})$/.exec(p);
  return m ? `+55 (${m[1]}) ${m[2]}-${m[3]}` : `+${p}`;
}
// by whole characters (an emoji is two UTF-16 units, or several joined): never half an emoji.
// Letters first ("🌸 Ana Lima" -> "AL"); a name with no letters shows its first emoji.
const graphemes = (s) => (window.Intl && Intl.Segmenter
  ? [...new Intl.Segmenter('pt-BR', { granularity: 'grapheme' }).segment(s)].map((g) => g.segment)
  : Array.from(s));
function initials(name) {
  const words = String(name || '').trim().split(/\s+/).filter((w) => /[\p{L}\p{N}]/u.test(w));
  const first = (w) => (graphemes(w).find((g) => /[\p{L}\p{N}]/u.test(g)) || '').toUpperCase();
  if (words.length) return first(words[0]) + (words.length > 1 ? first(words[words.length - 1]) : '');
  return graphemes(String(name || '').trim())[0] || '';
}
function hue(text) {
  let h = 0;
  for (const ch of text) h = (h * 31 + ch.charCodeAt(0)) % 360;
  return h;
}
const paintAvatar = (el, name) => { el.textContent = initials(name) || '?'; el.style.setProperty('--h', hue(name)); };
const el = (tag, cls, text) => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
};
// a message's text with its links clickable (they open in Chrome through Hawk, never in this window)
const LINK = /\b(?:https?:\/\/|www\.)[^\s<>"']+/gi;
function linkify(text, cls = '') {
  const span = el('span', cls);
  const s = String(text || '');
  let at = 0;
  for (const m of s.matchAll(LINK)) {
    const url = m[0].replace(/[.,;:!?)\]}]+$/, ''); // "veja isso: https://x.com/a." -> without the dot
    if (m.index > at) span.append(s.slice(at, m.index));
    const a = el('a', 'link-out', url);
    a.href = /^https?:/i.test(url) ? url : `https://${url}`;
    a.title = `Abrir no Chrome: ${a.href}`;
    a.addEventListener('click', (e) => { e.preventDefault(); e.stopPropagation(); window.wa.openLink(a.href); });
    span.append(a);
    at = m.index + url.length;
  }
  if (at < s.length) span.append(s.slice(at));
  return span;
}
const STAR = '<svg viewBox="0 0 24 24"><path d="M12 3.5l2.6 5.3 5.9.9-4.3 4.1 1 5.8L12 16.9l-5.2 2.7 1-5.8-4.3-4.1 5.9-.9z"/></svg>';
const CROSS = '<svg viewBox="0 0 24 24"><path d="M7 7l10 10M17 7 7 17"/></svg>';
const SPARK = '<svg viewBox="0 0 24 24"><path d="M12 3l1.8 4.7L18.5 9.5l-4.7 1.8L12 16l-1.8-4.7L5.5 9.5l4.7-1.8z"/></svg>';
const live = () => bridge.state === 'ok';
