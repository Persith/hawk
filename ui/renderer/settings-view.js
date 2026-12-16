/* Hawk panel (src/renderer): Tabs, the gear (Ajustes) as a mosaic card grid + in-panel sub-screens,
   master service on/off switches, notch size, and colours. */
document.querySelectorAll('[data-goto]').forEach((el) =>
  el.addEventListener('click', (e) => {
    if (e.target.closest('.play-btn, [data-media]')) return; // media controls inside a card don't open its view
    pinned = true;
    setView(el.dataset.goto);
  }));
// ---------------------------------------------------------------- 1-step previous screen history for Ajustes and Atalhos
let prevForSettings = null; // { view, settingsSub, fmTemp } or null when opened directly
let prevForKeys = null;     // { view, settingsSub, fmTemp } or null when opened directly

function snapshotCurrentScreen() {
  return {
    view,
    settingsSub: currentSettingsPane,
    fmTemp: !!(typeof window.isFmTemp === 'function' && window.isFmTemp()),
  };
}

function syncSettingsHomeBack() {
  const head = $('setHomeHead');
  if (!head) return;
  head.hidden = !prevForSettings || !!currentSettingsPane;
}

function syncKeysBack() {
  const btn = $('keysBack');
  if (!btn) return;
  btn.hidden = !prevForKeys;
}

function restoreScreenSnap(snap) {
  if (!snap) { setView('home'); return; }
  if (snap.view === 'home' && typeof window.setFmTemp === 'function') {
    window.setFmTemp(!!snap.fmTemp);
  }
  if (snap.view === 'settings') {
    setView('settings');
    if (snap.settingsSub) openSettingsSub(snap.settingsSub);
    else closeSettingsSub(true);
    return;
  }
  setView(snap.view);
}

function enterSettings(subPane = null) {
  if (typeof window.guardUnsavedCust === 'function' && window.guardUnsavedCust(() => enterSettings(subPane))) return;
  pinned = true;
  if (expanded && !['settings', 'size', 'colors', 'menucolors', 'eyes', 'quicktab-pick'].includes(view)) {
    prevForSettings = (view === 'keys' && prevForKeys) ? { ...prevForKeys } : snapshotCurrentScreen();
  } else if (!expanded) {
    prevForSettings = null;
  }
  if (subPane) openSettingsSub(subPane);
  else closeSettingsSub(false);
  syncSettingsHomeBack();
  setView('settings');
}
window.enterSettings = enterSettings;

function goBackFromSettings() {
  if (typeof window.guardUnsavedCust === 'function' && window.guardUnsavedCust(() => goBackFromSettings())) return;
  const snap = prevForSettings;
  prevForSettings = null;
  closeSettingsSub(false);
  syncSettingsHomeBack();
  restoreScreenSnap(snap);
}
window.goBackFromSettings = goBackFromSettings;
window.hasPrevForSettings = () => !!prevForSettings;

function enterKeys(explicitSnap = null) {
  if (typeof window.guardUnsavedCust === 'function' && window.guardUnsavedCust(() => enterKeys(explicitSnap))) return;
  pinned = true;
  if (explicitSnap) {
    prevForKeys = explicitSnap;
  } else if (expanded && view !== 'keys') {
    prevForKeys = snapshotCurrentScreen();
  } else if (!expanded) {
    prevForKeys = null;
  }
  syncKeysBack();
  setView('keys');
}
window.enterKeys = enterKeys;

function goBackFromKeys() {
  const snap = prevForKeys;
  prevForKeys = null;
  syncKeysBack();
  restoreScreenSnap(snap);
}
window.goBackFromKeys = goBackFromKeys;
window.hasPrevForKeys = () => !!prevForKeys;

// ⋯ opens the Ajustes screen; pressing it again goes back to where you were.
$('menuBtn').addEventListener('click', () => {
  pinned = true;
  if (['settings', 'size', 'colors', 'menucolors', 'eyes', 'quicktab-pick'].includes(view)) {
    goBackFromSettings();
  } else {
    enterSettings(null);
  }
});
// the keyboard button: the Atalhos screen (every shortcut); pressing it again goes back
$('keysBtn').addEventListener('click', () => {
  pinned = true;
  if (view === 'keys') goBackFromKeys();
  else enterKeys(null);
});
if ($('setHomeBack')) {
  $('setHomeBack').addEventListener('click', (e) => {
    e.stopPropagation();
    goBackFromSettings();
  });
}
if ($('keysBack')) {
  $('keysBack').addEventListener('click', (e) => {
    e.stopPropagation();
    goBackFromKeys();
  });
}
document.querySelectorAll('[data-setting]').forEach((el) =>
  el.addEventListener('change', () => api.setSetting(el.dataset.setting, el.checked)));

// ---------------------------------------------------------------- master services state (18 services, all true by default)
const ALL_SERVICE_IDS = [
  'water', 'timer', 'ambient', 'notes', 'shot', 'picker', 'ocr', 'convert', 'markitdown',
  'devkit', 'claude', 'antigravity', 'chatgpt', 'whatsapp', 'music', 'devices', 'phone', 'kvm',
];
const servicesState = Object.fromEntries(ALL_SERVICE_IDS.map((id) => [id, true]));
let servicesUnavailable = {};
window.hawkServices = servicesState;
const isServiceUnavailable = (id) => !!(servicesUnavailable && id in servicesUnavailable);
const serviceUnavailableReason = (id) => (servicesUnavailable && servicesUnavailable[id]) || '';
window.isServiceUnavailable = isServiceUnavailable;
window.serviceUnavailableReason = serviceUnavailableReason;
window.isServiceOn = (id) => !id || (!isServiceUnavailable(id) && servicesState[id] !== false);

let lastSettings = {};
let currentSettingsPane = null;
window. getSettingsSub = () => currentSettingsPane;

const SERVICE_SHORTCUTS = {
  music: ['prev', 'play', 'next', 'voldown', 'volup'],
  devices: ['bt', 'mic'],
  timer: ['timer'],
  picker: ['picker', 'colors'],
  ocr: ['ocr', 'texts'],
  shot: ['shot'],
  notes: ['notes'],
};
const SHORTCUT_FALLBACKS = {
  toggle: 'Ctrl+Alt+H',
  prev: 'Ctrl+Alt+J', play: 'Ctrl+Alt+K', next: 'Ctrl+Alt+L', voldown: 'Ctrl+Alt+,', volup: 'Ctrl+Alt+.',
  mic: 'Ctrl+Alt+M', bt: 'Ctrl+Alt+B', timer: 'Ctrl+Alt+P',
  picker: 'Ctrl+Alt+C', colors: 'Ctrl+Alt+V',
  ocr: 'Ctrl+Alt+T', texts: 'Ctrl+Alt+Y',
  shot: 'Ctrl+Alt+S', notes: 'Ctrl+Alt+N',
};
const scLabel = (id) => (typeof window.shortcutLabel === 'function' && window.shortcutLabel(id)) || SHORTCUT_FALLBACKS[id] || '';

const SET_SVG = (body) => `<svg viewBox="0 0 24 24" aria-hidden="true">${body}</svg>`;
const SET_SECTIONS = [
  { title: 'Geral e aparência', kind: 'system', cards: [
    { id: 'geral', title: 'Geral', color: '#8e8e93',
      icon: '<path d="M10.3 2.6a1.7 1.7 0 0 1 3.4 0l.1.9a1.7 1.7 0 0 0 2.5 1.1l.8-.5a1.7 1.7 0 0 1 2.4 2.4l-.5.8a1.7 1.7 0 0 0 1.1 2.5l.9.1a1.7 1.7 0 0 1 0 3.4l-.9.1a1.7 1.7 0 0 0-1.1 2.5l.5.8a1.7 1.7 0 0 1-2.4 2.4l-.8-.5a1.7 1.7 0 0 0-2.5 1.1l-.1.9a1.7 1.7 0 0 1-3.4 0l-.1-.9a1.7 1.7 0 0 0-2.5-1.1l-.8.5a1.7 1.7 0 0 1-2.4-2.4l.5-.8a1.7 1.7 0 0 0-1.1-2.5l-.9-.1a1.7 1.7 0 0 1 0-3.4l.9-.1a1.7 1.7 0 0 0 1.1-2.5l-.5-.8a1.7 1.7 0 0 1 2.4-2.4l.8.5a1.7 1.7 0 0 0 2.5-1.1z" fill="none" stroke-width="2" stroke-linejoin="round"/><circle cx="12" cy="12" r="3" fill="none" stroke-width="2"/>',
      sub: () => {
        const upd = typeof window.updateCardSummary === 'function' ? window.updateCardSummary() : '';
        return upd || (lastSettings.fullMenu ? 'Menu completo' : 'Menu compacto');
      } },
    { id: 'personalizar', title: 'Personalizar o Hawk', color: '#ff9f0a',
      icon: '<path d="M12 3a9 9 0 1 0 0 18c1 0 1.6-.8 1.6-1.6 0-.5-.2-.9-.5-1.2-.3-.3-.5-.7-.5-1.2 0-.9.7-1.6 1.6-1.6H16a5 5 0 0 0 5-5c0-4-4-7.4-9-7.4z" fill="none" stroke-width="1.9" stroke-linejoin="round"/><circle cx="7.5" cy="11" r="1.4"/><circle cx="10" cy="7" r="1.4"/><circle cx="14.5" cy="7" r="1.4"/>',
      sub: () => (lastSettings.clockMode ? 'Modo Relógio ativo' : `Olhos: ${($('eyesNow') && $('eyesNow').textContent) || 'Padrão'}`) },
    { id: 'keys', title: 'Atalhos do Teclado', color: '#98a2b3',
      icon: '<rect x="2" y="6" width="20" height="12" rx="2.5" fill="none" stroke-width="1.9"/><path d="M6 10h.01M10 10h.01M14 10h.01M18 10h.01M7 14h10" fill="none" stroke-width="2" stroke-linecap="round"/>',
      shortcut: () => scLabel('toggle'),
      sub: () => scLabel('toggle') },
    { id: 'quicktabs', title: 'Personalizar atalhos do menu rápido', color: '#5e5ce6',
      icon: '<rect x="3" y="5" width="18" height="14" rx="2.5" fill="none" stroke-width="1.9"/><path d="M7 10h2M11 10h2M15 10h2M7 14h10" fill="none" stroke-width="2" stroke-linecap="round"/>',
      sub: () => (typeof window.quickTabSummary === 'function' ? window.quickTabSummary() : 'Teclas T, Y, U, I, O, P') },
  ] },
  { title: 'Serviços', kind: 'tools', cards: [
    { id: 'claude', title: 'Claude Code', color: '#e8743b', img: 'icons/claude.svg', service: true },
    { id: 'antigravity', title: 'Antigravity', color: '#4b85f8', img: 'icons/antigravity-tab.svg', service: true },
    { id: 'chatgpt', title: 'GPT Codex', color: '#10a37f', img: 'icons/chatgpt.svg', service: true },
    { id: 'whatsapp', title: 'WhatsApp', color: '#1daa61', wa: true, service: true },
    { id: 'music', title: 'Música', color: '#3d63dd', service: true,
      icon: '<path d="M9 18V5l12-2v13" fill="none" stroke-width="2"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/>',
      shortcut: () => scLabel('play') },
    { id: 'ambient', title: 'Sons Ambientes', color: '#9d9bff', service: true,
      icon: '<path d="M4 13a8 8 0 0 1 16 0" fill="none" stroke-width="2" stroke-linecap="round"/><rect x="3" y="13" width="4.5" height="7" rx="1.8"/><rect x="16.5" y="13" width="4.5" height="7" rx="1.8"/>' },
    { id: 'timer', title: 'Temporizador', color: '#ffc53d', tabIco: 'timer', service: true,
      shortcut: () => scLabel('timer') },
    { id: 'water', title: 'Lembrete de Água', color: '#3d9bff', service: true,
      icon: '<path d="M12 2.5c3.6 4.4 6.5 8.2 6.5 11.6a6.5 6.5 0 0 1-13 0C5.5 10.7 8.4 6.9 12 2.5z" fill="none" stroke-width="2" stroke-linejoin="round"/>' },
    { id: 'notes', title: 'Notas e A Fazer', color: '#D8B006', service: true,
      icon: '<path d="M6 3.5h9l3.5 3.5v13.5H6z" fill="none" stroke-width="2" stroke-linejoin="round"/><path d="M9 11h6M9 15h4" fill="none" stroke-width="2" stroke-linecap="round"/>',
      shortcut: () => scLabel('notes') },
    { id: 'shot', title: 'Captura de Tela', color: '#64d2ff', service: true,
      icon: '<path d="M4 8.5A1.5 1.5 0 0 1 5.5 7h2l1.5-2h6l1.5 2h2A1.5 1.5 0 0 1 20 8.5v9a1.5 1.5 0 0 1-1.5 1.5h-13A1.5 1.5 0 0 1 4 17.5z" fill="none" stroke-width="2" stroke-linejoin="round"/><circle cx="12" cy="13" r="3.4" fill="none" stroke-width="2"/>',
      shortcut: () => scLabel('shot') },
    { id: 'picker', title: 'Coletor de Cor', color: '#ff6b9a', service: true,
      icon: '<path d="m14.5 4.5 5 5M17 2l5 5-3 3-5-5z" fill="none" stroke-width="2" stroke-linejoin="round"/><path d="m14 7-9.5 9.5L3 21l4.5-1.5L17 10" fill="none" stroke-width="2" stroke-linejoin="round"/>',
      shortcut: () => scLabel('picker') },
    { id: 'ocr', title: 'Coletor de Texto', color: '#ffd60a', service: true,
      icon: '<path d="M4 7V4h3M17 4h3v3M20 17v3h-3M7 20H4v-3" fill="none" stroke-width="2" stroke-linecap="round"/><path d="M8.5 9h7M12 9v7" fill="none" stroke-width="2.2" stroke-linecap="round"/>',
      shortcut: () => scLabel('ocr') },
    { id: 'convert', title: 'Conversão de Arquivos', color: '#30d158', service: true,
      icon: '<path d="M4 7h11M11 3l4 4-4 4M20 17H9M13 13l-4 4 4 4" fill="none" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>' },
    { id: 'markitdown', title: 'Conversor MarkItDown', color: '#8b6cf6', tabIco: 'markdown', service: true },
    { id: 'devkit', title: 'Kit Desenvolvedor', color: '#4b85f8', service: true,
      icon: '<path d="M8 7l-5 5 5 5M16 7l5 5-5 5M14 4l-4 16" fill="none" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>' },
    { id: 'devices', title: 'Bluetooth e Dispositivos', color: '#64d2ff', service: true,
      icon: '<path d="m7 7 10 10-5 5V2l5 5L7 17" fill="none" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>',
      shortcut: () => scLabel('bt') },
    { id: 'phone', title: 'Gerenciar Arquivos Celular', color: '#3ddc84', service: true,
      icon: '<rect x="6.5" y="2.5" width="11" height="19" rx="2.5" fill="none" stroke-width="2"/><path d="M10.5 18h3" fill="none" stroke-width="2" stroke-linecap="round"/>' },
    { id: 'kvm', title: 'Compartilhamento de Teclado e Mouse', color: '#4b85f8', service: true,
      icon: '<path d="M6 3l12 8-5.2 1.2L15.5 18l-2.3 1-2.7-5.7L6 17z" fill="none" stroke-width="2" stroke-linejoin="round"/>' },
  ] },
];
const ALL_SET_CARDS = SET_SECTIONS.flatMap((s) => s.cards);

const TAB_ICO_FALLBACK = {
  markdown: '<svg class="tab-ico" viewBox="0 0 24 24"><path class="fill" d="M6 2h8.5L20 7.5V20a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2z"/><path class="cut" d="M7.5 17.5v-6l2.25 2.75L12 11.5v6M16 11.5v6m-2-2 2 2 2-2"/></svg>',
  timer: '<svg class="tab-ico" viewBox="0 0 24 24"><rect class="fill" x="9.5" y="1.5" width="5" height="3" rx="1"/><path class="fill" d="M17.6 5.6l1.4-1.4 1.6 1.6-1.4 1.4z"/><circle class="fill" cx="12" cy="13.5" r="8.5"/><path class="cut" d="M12 13.5V9M12 13.5l3 2"/></svg>',
};

function makeSetIcon(c) {
  const s = document.createElement('span');
  s.className = 'fm-ico';
  if (c.img) { const i = document.createElement('img'); i.src = c.img; i.alt = ''; s.append(i); }
  else if (c.wa) { const i = document.createElement('i'); i.className = 'wa-logo'; s.append(i); }
  else if (c.tabIco) {
    const t = document.querySelector(`.tab[data-open="${c.tabIco}"] svg, .tab[data-goto="${c.tabIco}"] svg`);
    if (t) s.append(t.cloneNode(true));
    else if (TAB_ICO_FALLBACK[c.tabIco]) s.innerHTML = TAB_ICO_FALLBACK[c.tabIco];
  } else s.innerHTML = SET_SVG(c.icon);
  return s;
}

function serviceCardStatus(c) {
  if (!c.service) return c.sub ? c.sub() : 'Ativo';
  if (isServiceUnavailable(c.id)) return 'Em desenvolvimento para Linux';
  if (!isServiceOn(c.id)) return 'Desativado';
  const sc = c.shortcut ? c.shortcut() : '';
  return sc ? `Ativo · ${sc}` : 'Ativo';
}

function buildSetCard(c, section) {
  const b = document.createElement('button');
  const unavail = c.service && isServiceUnavailable(c.id);
  const on = !c.service || (!unavail && isServiceOn(c.id));
  b.className = `fm-card set-card ${section.kind}${on ? '' : ' off'}`;
  b.dataset.setCard = c.id;
  b.style.setProperty('--fc', c.color);
  const top = document.createElement('span');
  top.className = 'fm-top';
  top.append(makeSetIcon(c));
  if (on && c.shortcut) {
    const k = document.createElement('kbd');
    k.className = 'key fm-key';
    k.textContent = c.shortcut();
    top.append(k);
  }
  const text = document.createElement('span');
  text.className = 'fm-text';
  const t = document.createElement('b');
  t.textContent = c.title;
  const sub = document.createElement('small');
  sub.className = 'fm-sub';
  sub.textContent = serviceCardStatus(c);
  text.append(t, sub);
  b.title = unavail ? `${c.title} — ${serviceUnavailableReason(c.id)}` : `${c.title} — ${sub.textContent}`;
  b.append(top, text);
  b.addEventListener('click', (e) => {
    e.stopPropagation();
    if (c.id === 'keys') {
      enterKeys({ view: 'settings', settingsSub: null, fmTemp: false });
      return;
    }
    openSettingsSub(c.id);
  });
  return b;
}

function renderSettingsCards() {
  const root = $('setHome');
  if (!root) return;
  root.replaceChildren(...SET_SECTIONS.map((sec) => {
    const box = document.createElement('section');
    box.className = `fm-section ${sec.kind}`;
    const h = document.createElement('h3');
    h.className = 'fm-title';
    h.textContent = sec.title;
    const grid = document.createElement('div');
    grid.className = 'fm-grid';
    grid.append(...sec.cards.map((c) => buildSetCard(c, sec)));
    box.append(h, grid);
    return box;
  }));
}
window.renderSettingsCards = renderSettingsCards;

function renderServiceShortcutHints() {
  document.querySelectorAll('.set-hint[data-shortcut-for]').forEach((el) => {
    const svcId = el.dataset.shortcutFor;
    const ids = SERVICE_SHORTCUTS[svcId] || [];
    const labels = ids.map(scLabel).filter(Boolean);
    if (!labels.length) { el.hidden = true; return; }
    el.hidden = false;
    const prefix = document.createElement('span');
    prefix.textContent = labels.length > 1 ? 'Atalhos: ' : 'Atalho: ';
    const frag = [prefix];
    labels.forEach((lbl, idx) => {
      if (idx > 0) frag.push(', ');
      const k = document.createElement('kbd');
      k.className = 'key';
      k.textContent = lbl;
      frag.push(k);
    });
    frag.push(' · ');
    const link = document.createElement('button');
    link.type = 'button';
    link.className = 'set-hint-link';
    link.textContent = 'Alterar em Atalhos do Teclado';
    link.addEventListener('click', (e) => {
      e.preventDefault();
      e.stopPropagation();
      if (typeof window.openShortcutsFor === 'function') window.openShortcutsFor(svcId);
    });
    frag.push(link);
    el.replaceChildren(...frag);
  });
}
window.renderServiceShortcutHints = renderServiceShortcutHints;

// the note on a service's settings that has no version for this system (Linux)
function renderUnavailNote() {
  const subEl = $('setSub');
  if (!subEl) return;
  let note = $('setUnavailNote');
  if (!note) {
    note = document.createElement('div');
    note.id = 'setUnavailNote';
    note.className = 'set-unavail-note';
    const head = subEl.querySelector('.set-sub-head');
    if (head) head.after(note);
    else subEl.append(note);
  }
  const svcId = currentSettingsPane;
  note.hidden = !(svcId && isServiceUnavailable(svcId));
  if (note.hidden) return;
  const title = document.createElement('b');
  title.textContent = 'Indisponível no Linux nesta fase';
  const sub = document.createElement('small');
  sub.textContent = serviceUnavailableReason(svcId);
  note.replaceChildren(title, sub);
}

function openSettingsSub(paneId) {
  const card = ALL_SET_CARDS.find((c) => c.id === paneId);
  if (!card) return;
  currentSettingsPane = paneId;
  $('setHome').hidden = true;
  $('setSub').hidden = false;
  syncSettingsHomeBack();
  document.querySelectorAll('#setSub .set-pane').forEach((p) => {
    const match = p.dataset.pane === paneId;
    p.hidden = !match;
    if (match && card.service) p.classList.toggle('service-off', !isServiceOn(paneId));
  });
  renderUnavailNote();
  const titleEl = $('setSubTitle');
  if (titleEl) {
    const ico = makeSetIcon(card);
    titleEl.style.setProperty('--fc', card.color);
    const txt = document.createElement('span');
    txt.textContent = card.title;
    titleEl.replaceChildren(ico, txt);
  }
  renderServiceShortcutHints();
  if ($('settingsRoot')) $('settingsRoot').scrollTop = 0;
  if (typeof renderBarTitle === 'function') renderBarTitle();
  if (view === 'settings') fitPanel();
}
window.openSettingsSub = openSettingsSub;

function closeSettingsSub(refit = true) {
  currentSettingsPane = null;
  renderUnavailNote();
  if ($('setSub')) $('setSub').hidden = true;
  if ($('setHome')) $('setHome').hidden = false;
  syncSettingsHomeBack();
  renderSettingsCards();
  if ($('settingsRoot')) $('settingsRoot').scrollTop = 0;
  if (typeof renderBarTitle === 'function') renderBarTitle();
  if (refit && view === 'settings') fitPanel();
}
window.closeSettingsSub = closeSettingsSub;

// Hawk closed: Ajustes resets to the card grid and clears previous-screen history
function foldSettings() {
  prevForSettings = null;
  prevForKeys = null;
  syncKeysBack();
  closeSettingsSub(false);
}

if ($('setSubBack')) {
  $('setSubBack').addEventListener('click', (e) => {
    e.stopPropagation();
    closeSettingsSub(true);
  });
}

function syncServiceEffects() {
  ALL_SERVICE_IDS.forEach((id) => {
    const on = isServiceOn(id);
    document.body.classList.toggle(`svc-off-${id}`, !on);
  });
  document.querySelectorAll('[data-service]').forEach((el) => {
    const id = el.dataset.service;
    const unavail = isServiceUnavailable(id);
    el.checked = !unavail && isServiceOn(id);
    el.disabled = unavail;
    const pane = el.closest('.set-pane');
    if (pane) pane.classList.toggle('service-off', !el.checked);
  });
  renderUnavailNote();
  if (!isServiceOn('ambient') && typeof window.stopAmbient === 'function') window.stopAmbient();
  if (!isServiceOn('water')) {
    island.classList.remove('water-due');
    document.body.classList.remove('water-waiting');
  }
  if (!isServiceOn('timer')) island.classList.remove('timer-on', 'timer-done', 'timer-long');
  if (!isServiceOn('devices')) island.classList.remove('mic-muted', 'bt-peeking', 'bt-alert');
  if (!isServiceOn('music')) island.classList.remove('peeking', 'peek-volume', 'music', 'has-media');
  if (!isServiceOn('whatsapp')) island.classList.remove('wa-msgs');
  if (!isServiceOn('devkit') && view === 'devkit') setView('home');
  if (!isServiceOn('notes') && view === 'notes') setView('home');

  if (typeof window.updateCompactWidth === 'function') window.updateCompactWidth();
  if (typeof window.renderHome === 'function') window.renderHome(true);
  if (typeof window.renderEyes === 'function') window.renderEyes();
  renderSettingsCards();
  if (typeof window.refreshQuickTabs === 'function') window.refreshQuickTabs();
  if (typeof window.applyMode === 'function') {
    if (typeof window.invalidateFullMenu === 'function') window.invalidateFullMenu();
    window.applyMode();
  }
  if (typeof window.renderShortcuts === 'function') window.renderShortcuts();
}

function applyServices(map) {
  if (!map || typeof map !== 'object') return;
  if (map._unavailable && typeof map._unavailable === 'object') {
    servicesUnavailable = { ...map._unavailable };
  }
  ALL_SERVICE_IDS.forEach((id) => {
    if (id in map) servicesState[id] = map[id] !== false;
  });
  syncServiceEffects();
}

document.querySelectorAll('[data-service]').forEach((el) => {
  el.checked = isServiceOn(el.dataset.service);
  el.addEventListener('change', async () => {
    const id = el.dataset.service;
    const on = el.checked;
    servicesState[id] = on;
    syncServiceEffects();
    if (api.setService) await api.setService(id, on).catch(() => null);
  });
});

document.querySelectorAll('[data-open-service]').forEach((btn) => {
  btn.addEventListener('click', () => {
    const id = btn.dataset.openService;
    if (!isServiceOn(id)) return;
    if (id === 'ambient' && typeof openSoundsView === 'function') openSoundsView();
    else if (id === 'timer' && typeof openTimerView === 'function') openTimerView();
    else if (id === 'water' && typeof openWaterView === 'function') openWaterView();
    else if (id === 'notes' && typeof openNotes === 'function') openNotes();
    else if (id === 'shot' && api.shotToggle) { setExpanded(false); setTimeout(() => api.shotToggle(), 450); }
    else if (id === 'devkit') { if (typeof window.openDevkitView === 'function') window.openDevkitView(); else if (api.devkitOpen) api.devkitOpen(); }
    else if (id === 'devices' && api.devCmd) { setExpanded(false); setTimeout(() => api.devCmd('show'), 450); }
    else if (id === 'phone' && api.phoneOpen) { setExpanded(false); setTimeout(() => api.phoneOpen(), 450); }
    else if (id === 'kvm' && api.kvmOpen) { setExpanded(false); setTimeout(() => api.kvmOpen(), 450); }
  });
});

document.querySelectorAll('[data-app]').forEach((b) => b.addEventListener('click', () => api.appCmd(b.dataset.app)));

if (api.onServices) api.onServices(applyServices);
if (api.servicesState) api.servicesState().then(applyServices).catch(() => {});
api.onSettings((s) => {
  lastSettings = s || {};
  window.hawkFollowMouse = !!(s && s.followMouse !== false);
  if (window.HawkEyes && HawkEyes.setClockMode) {
    HawkEyes.setClockMode(!!(s && s.clockMode));
  } else {
    document.body.classList.toggle('clock-mode', !!(s && s.clockMode));
  }
  syncSizeClockLock();
  syncWaAiUi(lastSettings);
  if (s && s.services && typeof s.services === 'object') applyServices(s.services);
  else renderSettingsCards();
});
renderSettingsCards();

// ---------------------------------------------------------------- WhatsApp IA setup (Ajustes → WhatsApp)
let waAiTesting = false;
let waAiTestMsg = '';
let waAiTestErr = false;
const WA_AI_NAMES = { claude: 'Claude', codex: 'Codex', gemini: 'Gemini' };
const WA_AI_PROGRAMS = { claude: 'Claude Code', codex: 'Codex', gemini: 'Gemini CLI' };
// the AI picked for the suggestions; none yet = no tutorial until one is picked (an older Hawk only had Claude)
const waAiOf = (s) => (s && WA_AI_NAMES[s.waAi] ? s.waAi : (s && s.waAiReady === true ? 'claude' : null));

function syncWaAiUi(s = lastSettings) {
  const ai = waAiOf(s);
  document.querySelectorAll('#waAiPick .wa-ai-opt').forEach((b) => {
    b.classList.toggle('on', b.dataset.ai === ai);
    b.setAttribute('aria-checked', String(b.dataset.ai === ai));
  });
  document.querySelectorAll('[data-ai-steps]').forEach((ol) => { ol.hidden = ol.dataset.aiSteps !== ai; });
  if ($('waAiName')) $('waAiName').textContent = WA_AI_NAMES[ai] || 'Claude';
  if ($('waAiBox')) $('waAiBox').classList.toggle('no-ai', !ai);
  const ready = !!(ai && s && s.waAiReady === true);
  document.querySelectorAll('.wa-ai-gated').forEach((row) => {
    row.classList.toggle('is-locked', !ready);
    const input = row.querySelector('input[data-setting]');
    if (!input) return;
    const key = input.dataset.setting;
    input.disabled = !ready;
    input.checked = ready && !!(s && s[key] === true);
  });
  if ($('waAiBadge')) $('waAiBadge').hidden = !ready;
  if ($('waAiTestBtn')) {
    $('waAiTestBtn').hidden = ready || !ai;
    $('waAiTestBtn').disabled = waAiTesting;
    $('waAiTestBtn').textContent = waAiTesting ? 'Testando…' : 'Testar conexão';
  }
  if ($('waAiRetestBtn')) {
    $('waAiRetestBtn').hidden = !ready;
    $('waAiRetestBtn').disabled = waAiTesting;
    $('waAiRetestBtn').textContent = waAiTesting ? 'Testando…' : 'Testar de novo';
  }
  const stEl = $('waAiStatus');
  if (stEl) {
    if (waAiTesting) {
      stEl.hidden = false;
      stEl.className = 'wa-ai-status';
      stEl.textContent = `Testando conexão com o ${WA_AI_PROGRAMS[ai] || 'Claude Code'}…`;
    } else if (waAiTestMsg) {
      stEl.hidden = false;
      stEl.className = `wa-ai-status ${waAiTestErr ? 'is-error' : 'is-ok'}`;
      stEl.textContent = waAiTestMsg;
    } else {
      stEl.hidden = true;
      stEl.textContent = '';
    }
  }
}
window.syncWaAiUi = syncWaAiUi;

// pick the AI: its tutorial shows, and it must pass "Testar conexão" (wa_suggest.rs, settings::set_wa_ai)
document.querySelectorAll('#waAiPick .wa-ai-opt').forEach((b) => b.addEventListener('click', (e) => {
  e.preventDefault();
  e.stopPropagation();
  if (waAiTesting || waAiOf(lastSettings) === b.dataset.ai) return;
  waAiTestMsg = '';
  lastSettings = { ...lastSettings, waAi: b.dataset.ai, waAiReady: false };
  if (api.setWaAi) api.setWaAi(b.dataset.ai);
  syncWaAiUi(lastSettings);
  if (view === 'settings' && typeof fitPanel === 'function') fitPanel();
}));
// install links and the copy button inside the tutorials
document.querySelectorAll('.wa-ai-box .wa-setup-btn[data-url]').forEach((b) => b.addEventListener('click', (e) => {
  e.preventDefault();
  e.stopPropagation();
  if (api.openExternal) api.openExternal(b.dataset.url);
}));
document.querySelectorAll('.wa-ai-box [data-copy]').forEach((b) => b.addEventListener('click', (e) => {
  e.preventDefault();
  e.stopPropagation();
  if (!navigator.clipboard) return;
  navigator.clipboard.writeText(b.dataset.copy).then(() => {
    b.textContent = 'Copiado';
    setTimeout(() => { b.textContent = 'Copiar'; }, 1500);
  }, () => {});
}));

async function runWaAiTest() {
  if (waAiTesting || !api.waAiTest) return;
  waAiTesting = true;
  waAiTestMsg = '';
  waAiTestErr = false;
  syncWaAiUi(lastSettings);
  if (view === 'settings' && typeof fitPanel === 'function') fitPanel();
  const res = await api.waAiTest().catch(() => ({ ok: false, error: 'Não foi possível testar a conexão.' }));
  waAiTesting = false;
  if (res && res.ok) {
    lastSettings = { ...lastSettings, waAiReady: true };
    waAiTestErr = false;
    waAiTestMsg = '';
  } else {
    lastSettings = { ...lastSettings, waAiReady: false };
    waAiTestErr = true;
    const base = (res && res.error) || `O ${WA_AI_PROGRAMS[waAiOf(lastSettings)] || 'Claude Code'} não respondeu.`;
    const detail = res && res.detail && res.detail !== base ? ` (${res.detail})` : '';
    waAiTestMsg = `${base}${detail}`;
  }
  syncWaAiUi(lastSettings);
  if (view === 'settings' && typeof fitPanel === 'function') fitPanel();
}
if ($('waAiTestBtn')) $('waAiTestBtn').addEventListener('click', runWaAiTest);
if ($('waAiRetestBtn')) $('waAiRetestBtn').addEventListener('click', runWaAiTest);

// ---------------------------------------------------------------- notch size (Ajustes)
// --nw / --nh: the closed notch's horizontal / vertical size; unset = each docking mode's own default.
// def = the size used when nothing is set (the notch docked on a screen edge).
const SIZE = {
  notchW: { min: 100, max: 320, def: 168, css: '--nw', slider: 'sizeW', label: 'sizeWVal' },
  notchH: { min: 24, max: 60, def: 34, css: '--nh', slider: 'sizeH', label: 'sizeHVal' },
};
const IMAGE_THEMED_NOTCHES = new Set([]); // no style draws a head image over the notch today
const isImageThemedSize = () => !lastSettings.clockMode && !!(window.HawkEyes && IMAGE_THEMED_NOTCHES.has(HawkEyes.current));
let sizes = { notchW: null, notchH: null }; // saved values (null = default)
function applySizes(s) {
  const root = document.documentElement.style;
  Object.entries(SIZE).forEach(([key, { css }]) => {
    sizes[key] = Number.isInteger(s[key]) ? s[key] : null;
    if (sizes[key] !== null) root.setProperty(css, `${sizes[key]}px`); else root.removeProperty(css);
  });
  const w = sizes.notchW ?? SIZE.notchW.def;
  const h = sizes.notchH ?? SIZE.notchH.def;
  $('sizeNow').textContent = `${w} × ${h} px${sizes.notchW === null && sizes.notchH === null ? ' (padrão)' : ''}`;
}

function syncSizeClockLock() {
  const locked = !!(lastSettings && lastSettings.clockMode);
  ['sizeOpen', 'sizeW', 'sizeH', 'sizeScale', 'sizeDefault', 'sizeApply'].forEach((id) => {
    if ($(id)) $(id).disabled = locked;
  });
}

function syncSizeMode() {
  const prop = isImageThemedSize();
  if ($('sizeWRow')) $('sizeWRow').hidden = prop;
  if ($('sizeHRow')) $('sizeHRow').hidden = prop;
  if ($('sizePropRow')) $('sizePropRow').hidden = !prop;
  syncSizeClockLock();
}

// Tamanho screen: the sliders move a real-size copy of the notch; nothing is saved until Aplicar.
function showSizeDraft() {
  const pv = $('sizePreview').style;
  Object.entries(SIZE).forEach(([key, { slider, label }]) => {
    const el = $(slider);
    $(label).textContent = `${el.value} px`;
    fill(el);
    pv.setProperty(key === 'notchW' ? '--pw' : '--ph', `${el.value}px`);
  });
  const sc = $('sizeScale');
  if (sc) {
    fill(sc);
    const pct = Math.round((Number(sc.value) / SIZE.notchH.def) * 100);
    if ($('sizeScaleVal')) $('sizeScaleVal').textContent = `${pct}%`;
  }
}
function resetSizeDraft() {
  Object.entries(SIZE).forEach(([key, { slider, def }]) => { $(slider).value = sizes[key] ?? def; });
  if ($('sizeScale')) $('sizeScale').value = sizes.notchH ?? SIZE.notchH.def;
  showSizeDraft();
}
function saveSizeDraft() {
  if (lastSettings && lastSettings.clockMode) return;
  Object.entries(SIZE).forEach(([key, { slider, def }]) => {
    const v = Number($(slider).value);
    const val = v === def ? null : v;
    sizes[key] = val;
    api.setSize(key, val);
  });
  applySizes(sizes);
}
function openSize() {
  syncSizeMode();
  resetSizeDraft();
  setView('size');
}
const closeSize = () => setView('settings');
$('sizeOpen').addEventListener('click', openSize);
[$('sizeW'), $('sizeH')].forEach((el) => el.addEventListener('input', () => {
  if ($('sizeScale')) $('sizeScale').value = $('sizeH').value;
  showSizeDraft();
}));
if ($('sizeScale')) {
  $('sizeScale').addEventListener('input', () => {
    const h = Number($('sizeScale').value);
    const w = Math.max(SIZE.notchW.min, Math.min(SIZE.notchW.max, Math.round((SIZE.notchW.def * h) / SIZE.notchH.def)));
    $('sizeW').value = w;
    $('sizeH').value = h;
    showSizeDraft();
  });
}
$('sizeDefault').addEventListener('click', () => {
  Object.values(SIZE).forEach(({ slider, def }) => { $(slider).value = def; });
  if ($('sizeScale')) $('sizeScale').value = SIZE.notchH.def;
  showSizeDraft();
});
$('sizeCancel').addEventListener('click', () => { resetSizeDraft(); closeSize(); });
$('sizeApply').addEventListener('click', () => { saveSizeDraft(); closeSize(); });

// ---------------------------------------------------------------- colours (Ajustes → Personalizar Hawk & Cores do menu)
// First swatch = default (null). Panel colours stay dark so the white text keeps reading;
// a light colour picked with + flips the text to dark (body.light-panel).
const HAWK_COLOR_KEYS = ['panelColor', 'eyeColor', 'glintColor', 'borderColor'];
const MENU_COLOR_KEYS = ['menuColor', 'menuTextColor'];
const COLORS = {
  panelColor: { def: '#050506', css: '--panel', presets: ['#1a1a20', '#0d1b3d', '#24123d', '#0f2a1f', '#3a0f1a', '#2b1d0e'] },
  eyeColor: { def: '#e9f7ff', css: '--eye', presets: ['#4de3ff', '#45f59a', '#ff5fa2', '#ffd84d', '#ff8a3d', '#b388ff'] },
  // the reflection dot on each eye
  glintColor: { def: '#ffffff', css: '--glint', presets: ['#0b0b0d', '#4de3ff', '#45f59a', '#ff5fa2', '#ffd84d', '#b388ff'] },
  // def null: the first swatch is "Sem borda" (transparent)
  borderColor: { def: null, css: '--border', presets: ['#ffffff', '#8a8f98', '#4de3ff', '#45f59a', '#ff5fa2', '#ffd84d'] },
  // menu background and text colour (null = follows Hawk's panelColor / automatic luminance contrast)
  menuColor: { def: null, noneLabel: 'Padrão (segue a cor do Hawk)', css: '--menu-bg', presets: ['#050506', '#1a1a20', '#0d1b3d', '#24123d', '#0f2a1f', '#3a0f1a', '#f4f4f6', '#ebe5d9'] },
  menuTextColor: { def: null, noneLabel: 'Automático (contraste com o fundo)', css: '--menu-ink', presets: ['#f5f5f7', '#ffffff', '#111114', '#4de3ff', '#45f59a', '#ff5fa2', '#ffd84d', '#b388ff'] },
};
const NO_COLORS = () => ({ panelColor: null, eyeColor: null, glintColor: null, borderColor: null, menuColor: null, menuTextColor: null });
let colors = NO_COLORS(); // saved (what the real Hawk shows)
let colorDraft = NO_COLORS(); // being picked on the Personalizar / Cores do menu screen (only its preview shows it)
// colour picker popup open: the cursor leaves the island to use it, so don't fold the panel meanwhile
let pickingColor = false;

function luminance(hex) {
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255)
    .map((c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
// the CSS values a set of colours paints with
function paint(c) {
  const panel = c.panelColor || COLORS.panelColor.def;
  const lightNotch = luminance(panel) > 0.35;
  const menuBg = c.menuColor || panel;
  const lightMenu = luminance(menuBg) > 0.35;
  const menuInk = c.menuTextColor || (lightMenu ? '#111114' : '#f5f5f7');
  const menuInk2 = c.menuTextColor
    ? `color-mix(in srgb, ${c.menuTextColor} 64%, transparent)`
    : (lightMenu ? 'rgba(17, 17, 20, 0.66)' : 'rgba(245, 245, 247, 0.62)');
  const menuInk3 = c.menuTextColor
    ? `color-mix(in srgb, ${c.menuTextColor} 42%, transparent)`
    : (lightMenu ? 'rgba(17, 17, 20, 0.45)' : 'rgba(245, 245, 247, 0.38)');
  return {
    light: lightNotch,
    lightNotch,
    lightMenu,
    menuBg,
    menuInk,
    menuInk2,
    menuInk3,
    vars: {
      '--panel': panel,
      '--menu-bg': menuBg,
      // the default near-white eyes would vanish on a light Hawk: default to dark eyes there
      '--eye': c.eyeColor || (lightNotch ? '#1f2a3a' : COLORS.eyeColor.def),
      '--glint': c.glintColor || COLORS.glintColor.def,
      '--border': c.borderColor || 'transparent',
    },
  };
}

function applyColors(s) {
  colors = Object.fromEntries(Object.keys(COLORS).map((k) => [k, s[k] || null]));
  const { lightNotch, lightMenu, menuBg, menuInk, menuInk2, menuInk3, vars } = paint(colors);
  const root = document.documentElement.style;
  Object.entries(vars).forEach(([k, v]) => root.setProperty(k, v));
  if (colors.menuTextColor) {
    root.setProperty('--menu-ink', menuInk);
    root.setProperty('--menu-ink-2', menuInk2);
    root.setProperty('--menu-ink-3', menuInk3);
  } else {
    root.removeProperty('--menu-ink');
    root.removeProperty('--menu-ink-2');
    root.removeProperty('--menu-ink-3');
  }
  if (colors.eyeColor) root.setProperty('--user-eye', vars['--eye']);
  else root.removeProperty('--user-eye');
  if (colors.glintColor) root.setProperty('--user-glint', vars['--glint']);
  else root.removeProperty('--user-glint');
  if (window.HawkEyes && HawkEyes.setCustomColors) {
    HawkEyes.setCustomColors({
      eyeColor: colors.eyeColor ? vars['--eye'] : null,
      glintColor: colors.glintColor ? vars['--glint'] : null,
    });
  }
  document.body.classList.toggle('light-notch', lightNotch);
  document.body.classList.toggle('light-panel', lightMenu);
  if ($('sizePreview')) $('sizePreview').classList.toggle('light', lightNotch);
  // the Personalizar row shows the four current colours
  document.querySelectorAll('#custDots i').forEach((dot, i) => {
    const v = [vars['--panel'], vars['--eye'], vars['--glint'], colors.borderColor][i];
    if (v) dot.style.setProperty('--sw', v); else dot.style.removeProperty('--sw');
  });
  // the Cores do menu row shows the current menu background and text colours
  document.querySelectorAll('#menuCustDots i').forEach((dot, i) => {
    const v = [menuBg, menuInk][i];
    if (v) dot.style.setProperty('--sw', v); else dot.style.removeProperty('--sw');
  });
  if ($('menuCustNow')) {
    $('menuCustNow').textContent = !colors.menuColor && !colors.menuTextColor
      ? 'Fundo e cor do texto do painel aberto (padrão)'
      : `Fundo: ${colors.menuColor || 'padrão'} · Texto: ${colors.menuTextColor || 'automático'}`;
  }
}

// Personalizar screen: the preview and the swatches follow the colorDraft; nothing is saved until Aplicar.
function showDraft() {
  const { lightNotch, lightMenu, menuBg, menuInk, menuInk2, menuInk3, vars } = paint(colorDraft);
  const pv = $('custPreview');
  if (pv) {
    Object.entries(vars).forEach(([k, v]) => pv.style.setProperty(k, v));
    if (colorDraft.eyeColor) pv.style.setProperty('--user-eye', vars['--eye']);
    else pv.style.removeProperty('--user-eye');
    if (colorDraft.glintColor) pv.style.setProperty('--user-glint', vars['--glint']);
    else pv.style.removeProperty('--user-glint');
    pv.querySelectorAll('.eye').forEach((pvEye) => {
      if (colorDraft.eyeColor) pvEye.style.setProperty('--user-eye', vars['--eye']);
      else pvEye.style.removeProperty('--user-eye');
      if (colorDraft.glintColor) pvEye.style.setProperty('--user-glint', vars['--glint']);
      else pvEye.style.removeProperty('--user-glint');
    });
    pv.classList.toggle('light', lightNotch);
  }
  const menuStage = $('menuCustPreview');
  if (menuStage) {
    menuStage.classList.toggle('light', lightMenu);
    const panel = menuStage.querySelector('.menu-pv-panel');
    if (panel) {
      panel.style.setProperty('--pv-bg', menuBg);
      panel.style.setProperty('--pv-ink', menuInk);
      panel.style.setProperty('--pv-ink-2', menuInk2);
      panel.style.setProperty('--pv-ink-3', menuInk3);
    }
  }
  renderSwatches();
}
function openColors() {
  colorDraft = { ...colors };
  const caps = (window.HawkEyes && HawkEyes.capabilities && HawkEyes.capabilities()) || { color: true, glint: true };
  if ($('eyeColorRow')) $('eyeColorRow').classList.toggle('off', !caps.color);
  if ($('glintColorRow')) $('glintColorRow').classList.toggle('off', !caps.glint);
  showDraft();
  setView('colors');
}
function openMenuColors() {
  colorDraft = { ...colors };
  showDraft();
  setView('menucolors');
}
function saveHawkColorsDraft() {
  HAWK_COLOR_KEYS.forEach((k) => {
    const next = colorDraft[k] || null;
    if (next !== colors[k]) {
      colors[k] = next;
      api.setColor(k, next);
    }
  });
  applyColors(colors);
}
function saveMenuColorsDraft() {
  MENU_COLOR_KEYS.forEach((k) => {
    const next = colorDraft[k] || null;
    if (next !== colors[k]) {
      colors[k] = next;
      api.setColor(k, next);
    }
  });
  applyColors(colors);
}
function resetColorDraft() {
  colorDraft = { ...colors };
  showDraft();
}
const closeColors = () => setView('settings');
$('custOpen').addEventListener('click', openColors);
$('custDefault').addEventListener('click', () => {
  HAWK_COLOR_KEYS.forEach((k) => { colorDraft[k] = null; });
  showDraft();
});
$('custCancel').addEventListener('click', () => { resetColorDraft(); closeColors(); });
$('custApply').addEventListener('click', () => { saveHawkColorsDraft(); closeColors(); });

if ($('menuCustOpen')) $('menuCustOpen').addEventListener('click', openMenuColors);
if ($('menuCustDefault')) {
  $('menuCustDefault').addEventListener('click', () => {
    MENU_COLOR_KEYS.forEach((k) => { colorDraft[k] = null; });
    showDraft();
  });
}
if ($('menuCustCancel')) $('menuCustCancel').addEventListener('click', () => { resetColorDraft(); closeColors(); });
if ($('menuCustApply')) $('menuCustApply').addEventListener('click', () => { saveMenuColorsDraft(); closeColors(); });

window.isSettingsCustDirty = () => {
  if (view === 'colors') return HAWK_COLOR_KEYS.some((k) => (colorDraft[k] || null) !== (colors[k] || null));
  if (view === 'menucolors') return MENU_COLOR_KEYS.some((k) => (colorDraft[k] || null) !== (colors[k] || null));
  if (view === 'size') return Object.entries(SIZE).some(([key, { slider, def }]) => Number($(slider).value) !== (sizes[key] ?? def));
  return false;
};
window.saveSettingsCustDraft = () => {
  if (view === 'colors') saveHawkColorsDraft();
  else if (view === 'menucolors') saveMenuColorsDraft();
  else if (view === 'size') saveSizeDraft();
};
window.discardSettingsCustDraft = () => {
  if (view === 'colors' || view === 'menucolors') resetColorDraft();
  else if (view === 'size') resetSizeDraft();
};

function renderSwatches() {
  const draftPainted = paint(colorDraft);
  document.querySelectorAll('.swatches').forEach((box) => {
    const key = box.dataset.color;
    const cfg = COLORS[key];
    if (!cfg) return;
    const { def, css, presets } = cfg;
    const cur = colorDraft[key];
    const custom = cur && !presets.includes(cur) ? cur : null;
    const choose = (value) => { colorDraft[key] = value || null; showDraft(); };
    const defaultSwColor = key === 'menuColor'
      ? (colorDraft.panelColor || COLORS.panelColor.def)
      : key === 'menuTextColor'
        ? (draftPainted.lightMenu ? '#111114' : '#f5f5f7')
        : def;
    const swatch = (value, title) => {
      const b = document.createElement('button');
      const none = !value && !def; // "Sem borda": drawn as a crossed-out empty circle
      b.className = `swatch${none ? ' none' : ''}${(value || null) === cur ? ' on' : ''}`;
      if (!none) b.style.setProperty('--sw', value || defaultSwColor);
      b.title = title;
      b.setAttribute('aria-label', title);
      b.addEventListener('click', () => choose(value));
      return b;
    };
    // + : the native colour dialog; shows the custom colour once one is picked
    const pick = document.createElement('label');
    pick.className = `swatch custom${custom ? ' on' : ''}`;
    pick.title = 'Escolher outra cor';
    if (custom) pick.style.setProperty('--sw', custom);
    const input = document.createElement('input');
    input.type = 'color';
    input.value = cur || defaultSwColor || '#ffffff';
    input.addEventListener('click', () => { pickingColor = true; });
    // live on the preview while dragging in the picker
    input.addEventListener('input', () => {
      if (key === 'menuColor' || key === 'menuTextColor') {
        const tmp = { ...colorDraft, [key]: input.value.toLowerCase() };
        const p = paint(tmp);
        const menuStage = $('menuCustPreview');
        if (menuStage) {
          menuStage.classList.toggle('light', p.lightMenu);
          const panel = menuStage.querySelector('.menu-pv-panel');
          if (panel) {
            panel.style.setProperty('--pv-bg', p.menuBg);
            panel.style.setProperty('--pv-ink', p.menuInk);
            panel.style.setProperty('--pv-ink-2', p.menuInk2);
            panel.style.setProperty('--pv-ink-3', p.menuInk3);
          }
        }
        return;
      }
      $('custPreview').style.setProperty(css, input.value);
      const pvEye = $('custPreview').querySelector('.eye');
      if (pvEye && key === 'eyeColor') pvEye.style.setProperty('--user-eye', input.value);
      if (pvEye && key === 'glintColor') pvEye.style.setProperty('--user-glint', input.value);
    });
    input.addEventListener('change', () => { pickingColor = false; choose(input.value.toLowerCase()); });
    // closed without a choice: back to the colorDraft
    input.addEventListener('blur', () => { if (pickingColor) { pickingColor = false; showDraft(); } });
    pick.append(input);
    box.replaceChildren(swatch(null, cfg.noneLabel || (def ? 'Padrão' : 'Sem borda')), ...presets.map((c) => swatch(c, c)), pick);
  });
}

// ---------------------------------------------------------------- Linux UI adjustments
(function initLinuxUi() {
  if (!api || !api.platform) return;

  function showNotchNotice(title, sub, onClick) {
    if (typeof showBt !== 'function' || typeof textBlock !== 'function') return;
    const row = document.createElement('div');
    row.className = 'bt-row';
    if (onClick) {
      row.style.cursor = 'pointer';
      row.addEventListener('click', (e) => { e.stopPropagation(); onClick(); });
    }
    row.append(textBlock(title, sub));
    showBt([row], { ms: 6000 });
  }

  if (api.onLinuxOnTopWarn) {
    api.onLinuxOnTopWarn(() => {
      showNotchNotice('Hawk não ficou acima das janelas', 'Clique aqui para abrir o guia de configuração', () => {
        if (api.linuxOnbOpen) api.linuxOnbOpen();
      });
    });
  }
  if (api.onError) {
    api.onError((msg) => {
      if (msg) showNotchNotice('Indisponível no momento', String(msg));
    });
  }

  api.platform().then((info) => {
    if (!info || info.os !== 'linux') return;
    document.body.dataset.os = 'linux';

    const autoLbl = $('autostartLabel');
    if (autoLbl) autoLbl.textContent = 'Iniciar com o sistema';
    document.querySelectorAll('[data-win-shell]').forEach((el) => { el.textContent = 'terminal'; });

    const sysGroup = $('linuxSysGroup');
    if (sysGroup) sysGroup.hidden = false;
    const onTopSub = $('linuxOnTopSub');
    if (onTopSub) {
      const ok = !!(info.onTop && info.onTop.ok);
      onTopSub.textContent = ok
        ? `Confirmado (${info.onTop.method || info.desktop})`
        : 'Abra o guia para conferir ou ajustar seu compositor';
    }
    if ($('linuxOnbBtn') && api.linuxOnbOpen) {
      $('linuxOnbBtn').addEventListener('click', (e) => { e.stopPropagation(); api.linuxOnbOpen(); });
    }
    const secretWarn = $('linuxSecretWarn');
    if (secretWarn && info.features && info.features.secretService === false) {
      secretWarn.hidden = false;
    }
    const gameModeWarn = $('linuxGameModeWarn');
    if (gameModeWarn && info.desktop === 'gnome' && info.features && info.features.gameMode === 'limitado') {
      gameModeWarn.hidden = false;
    }

    const gptRow = $('chatgptAppRow');
    if (gptRow) gptRow.hidden = true;
    const gptNote = $('linuxGptNote');
    if (gptNote) gptNote.hidden = false;

    const convGlobalRow = $('convGlobalRow');
    if (convGlobalRow) {
      convGlobalRow.style.opacity = '0.55';
      convGlobalRow.style.pointerEvents = 'none';
      const sw = convGlobalRow.querySelector('input[data-setting="convertGlobal"]');
      if (sw) { sw.removeAttribute('data-setting'); sw.checked = false; sw.disabled = true; }
      const note = $('convGlobalNote');
      if (note) note.textContent = 'Indisponível no Linux — arraste o arquivo diretamente sobre o Hawk para converter';
    }

    const ocrBox = $('linuxOcrMissing');
    const ocrInfo = info.features && info.features.ocr;
    if (ocrBox && ocrInfo && (!ocrInfo.installed || !ocrInfo.hasPor) && ocrInfo.distroCmd) {
      ocrBox.hidden = false;
      if ($('linuxOcrCmd')) $('linuxOcrCmd').textContent = ocrInfo.distroCmd;
      if ($('linuxOcrCopy')) {
        $('linuxOcrCopy').addEventListener('click', (e) => {
          e.stopPropagation();
          if (api.pickerCopy) api.pickerCopy(ocrInfo.distroCmd);
        });
      }
      if ($('linuxOcrInstall') && api.convDistroInstall) {
        $('linuxOcrInstall').addEventListener('click', async (e) => {
          e.stopPropagation();
          const r = await api.convDistroInstall('ocr').catch(() => null);
          if (r && r.ok && r.ready) ocrBox.hidden = true;
          else if (r && r.error && $('linuxOcrCmd')) $('linuxOcrCmd').textContent = `${ocrInfo.distroCmd} — ${r.error}`;
        });
      }
    }

    const keysWarn = $('linuxKeysWarn');
    const gnomeBtn = $('linuxGnomeKeysBtn');
    const keysStatusRow = $('linuxKeysStatusRow');
    const keysStatus = $('linuxKeysStatus');
    const portalKeys = !!(info.features && info.features.portalGlobalShortcuts);
    if (keysWarn && info.session === 'wayland' && !portalKeys) {
      keysWarn.hidden = false;
      if (gnomeBtn && info.desktop === 'gnome' && api.linuxShortcutsGnome) {
        gnomeBtn.hidden = false;
        gnomeBtn.addEventListener('click', async (e) => {
          e.stopPropagation();
          const r = await api.linuxShortcutsGnome().catch(() => null);
          if (keysStatusRow && keysStatus) {
            keysStatusRow.hidden = false;
            keysStatus.textContent = r && r.ok
              ? `Atalhos configurados no GNOME (${r.count || ''}).`
              : (r && r.error) || 'Não foi possível aplicar atalhos no GNOME.';
          }
        });
      }
    }
  }).catch(() => {});
})();
