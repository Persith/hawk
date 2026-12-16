/* Hawk panel (src/renderer): Core of the panel: shared state, opening / closing, screens (views), the Ajustes panel height,
// Ctrl+Alt+T and the keyboard. */
const $ = (id) => document.getElementById(id);
const island = $('island');
const DEMO = !window.hawk;
const api = window.hawk || makeDemoApi();
if (DEMO) document.body.classList.add('demo');

// ---------------------------------------------------------------- view state
let expanded = false;
let pinned = false;
let hoverTimer = null;
let view = 'home';
let drag = null; // { x, y, moved } while the pointer is down on the island
// Opened with Ctrl+Alt+T and nothing pending: R / T / Y / U open the screens, Esc goes back to the home
// screen, and Ctrl+Alt+T or a click outside closes the panel (the mouse leaving it does not).
let keyboardMode = false;

// The agent detail screen shows Claude or Antigravity, depending on which card opened it.
const isDetail = (v) => v === 'claude' || v === 'antigravity' || v === 'codex';

// Closed, Hawk goes back to Início (once the closing animation is over): whatever screen it was on, it opens
// on Início next time. Ctrl+Alt+T with something waiting (Claude, Antigravity, a WhatsApp message) still goes
// straight to that screen: it picks it right before opening.
let homeTimer = null;
// Opening a screen that is taller than usual (the full menu, full-menu.js): its final height is known before
// opening, so the window takes it FIRST and the panel opens straight at its full size (it used to open cut,
// at the usual height, and grow a moment later, once the opening animation was over and it was measured).
let openSeq = 0; // a pending "size first, then open"; closing meanwhile cancels it
let sizedFirst = false;
let pendingCustAction = null;
function isCustDirty() {
  if (typeof window.isSettingsCustDirty === 'function' && window.isSettingsCustDirty()) return true;
  if (typeof window.isEyesCustDirty === 'function' && window.isEyesCustDirty()) return true;
  return false;
}
function isCustModalOpen() {
  const m = $('custUnsavedModal');
  return !!(m && !m.hidden);
}
function hideCustModal() {
  const m = $('custUnsavedModal');
  if (m) m.hidden = true;
}
function guardUnsavedCust(action) {
  if (!expanded || !isCustDirty()) return false;
  pendingCustAction = action;
  pinned = true;
  api.setInteractive(true);
  const m = $('custUnsavedModal');
  if (m) m.hidden = false;
  return true;
}
window.guardUnsavedCust = guardUnsavedCust;
function resolveCustModal(save) {
  if (save) {
    if (typeof window.saveSettingsCustDraft === 'function') window.saveSettingsCustDraft();
    if (typeof window.saveEyesCustDraft === 'function') window.saveEyesCustDraft();
  } else {
    if (typeof window.discardSettingsCustDraft === 'function') window.discardSettingsCustDraft();
    if (typeof window.discardEyesCustDraft === 'function') window.discardEyesCustDraft();
  }
  hideCustModal();
  const fn = pendingCustAction;
  pendingCustAction = null;
  if (fn) fn();
}
if ($('custUnsavedSave')) {
  $('custUnsavedSave').addEventListener('click', (e) => { e.stopPropagation(); resolveCustModal(true); });
}
if ($('custUnsavedDiscard')) {
  $('custUnsavedDiscard').addEventListener('click', (e) => { e.stopPropagation(); resolveCustModal(false); });
}

function setExpanded(on) {
  if (!on && expanded && (isCustModalOpen() || guardUnsavedCust(() => setExpanded(false)))) return;
  if (!on) { openSeq++; hideCustModal(); }
  if (expanded === on) return;
  if (on && !sizedFirst && typeof tallOpenHeight === 'function' && api.panelHeight) {
    const want = tallOpenHeight(view);
    if (want) {
      const seq = ++openSeq;
      clearTimeout(shrinkTimer);
      api.panelHeight(want).then((h) => {
        if (seq !== openSeq || expanded) return; // closed (or opened another way) meanwhile
        island.style.setProperty('--panel-h', `${h}px`);
        sizedFirst = true;
        try { setExpanded(true); } finally { sizedFirst = false; }
      }).catch(() => { if (seq === openSeq && !expanded) { sizedFirst = true; try { setExpanded(true); } finally { sizedFirst = false; } } });
      return;
    }
  }
  expanded = on;
  clearTimeout(homeTimer);
  if (!on) homeTimer = setTimeout(() => {
    if (expanded) return;
    if (typeof foldSettings === 'function') foldSettings(); // the Ajustes cards close too (settings-view.js)
    if (view !== 'home') setView('home');
  }, 700);
  // the song / the Bluetooth devices shown under the closed notch (music.js, devices.js)
  if (on) island.classList.remove('peeking', 'peek-volume', 'bt-peeking', 'bt-alert');
  if (on && typeof timerOpened === 'function') timerOpened(); // the Temporizador's "finalizado" (countdown.js)
  island.classList.toggle('expanded', on);
  island.classList.toggle('collapsed', !on);
  if (on && isDetail(view)) markSeen();
  if (!on) { pinned = false; keyboardMode = false; if (!drag) api.focus(false); } // blurring mid-drag would drop the pointer
  island.classList.toggle('keyboard', on && keyboardMode);
  renderHome(true); // the start screen's big card is picked again as the panel opens (and closes)
  renderHint();
  fitPanel();
}
// Ajustes: the panel grows to show every row (the window grows first, up to the screen; then it scrolls).
// Leaving it, the panel shrinks back and the window follows once the animation is over.
const PANEL_H = 262;
let fitSeq = 0;
let shrinkTimer = null;
// screens that grow the panel to show all their rows: view -> the element holding the rows
const TALL_VIEWS = { settings: '.settings', colors: '.cust', menucolors: '.menu-cust', eyes: '.eyes-pick', size: '.view[data-view="size"]', keys: '.keys-list', convert: '.cv', devkit: '.devkit-view', 'quicktab-pick': '.qt-pick-view' };
// the full menu (full-menu.js) makes Início one of them: the panel grows to show every card
const isTall = (v) => v in TALL_VIEWS || (v === 'home' && document.body.classList.contains('full-menu'));
// measured from the rows themselves (their height does not depend on the panel's, which may be mid-animation)
function settingsContentHeight() {
  const s = document.querySelector(TALL_VIEWS[view] || (view === 'home' ? '.fm' : '.settings'));
  if (!s || !s.children.length) return 0;
  const kids = [...s.children].filter((c) => !c.hidden && (c.offsetParent !== null || getComputedStyle(c).display !== 'none'));
  const gap = parseFloat(getComputedStyle(s).rowGap) || 0;
  // the bottom buttons (.set-actions / .size-actions) sit at the end with margin-top: auto: that margin is the room
  // left over, not content; counting it made the panel grow a little more on every measure
  const margins = (c) => (c.classList.contains('set-actions') || c.classList.contains('size-actions') ? 0
    : (parseFloat(getComputedStyle(c).marginTop) || 0) + (parseFloat(getComputedStyle(c).marginBottom) || 0));
  const rows = kids.reduce((n, c) => n + Math.max(c.getBoundingClientRect().height, c.scrollHeight) + margins(c), 0) + gap * Math.max(0, kids.length - 1);
  const px = (el, ...props) => props.reduce((n, p) => n + (parseFloat(getComputedStyle(el)[p]) || 0), 0);
  const panel = document.querySelector('.panel');
  const main = document.querySelector('main');
  // around the rows: the panel's padding, its top bar and bottom tabs, and the margins of <main>
  const others = [...panel.children].filter((c) => c !== main).reduce((n, c) => n + c.offsetHeight + px(c, 'marginTop', 'marginBottom'), 0);
  const chrome = px(panel, 'paddingTop', 'paddingBottom') + others + px(main, 'marginTop', 'marginBottom');
  return Math.ceil(chrome + rows + 4);
}
// the panel finished widening (opened straight into Ajustes): measure again at its real width
island.addEventListener('transitionend', (e) => {
  if (e.target === island && e.propertyName === 'width' && expanded && isTall(view)) fitPanel();
});
// extra: a card of Ajustes is opening (+) / closing (-) by that many px: resize now, without waiting
async function fitPanel(extra) {
  const seq = ++fitSeq;
  clearTimeout(shrinkTimer);
  if (expanded && isTall(view) && api.panelHeight) {
    // rows wrap differently while the panel is still widening: measure once a width transition has opened
    if (typeof extra !== 'number') {
      const opening = island.getAnimations().filter((a) => window.CSSTransition && a instanceof CSSTransition && a.transitionProperty === 'width');
      if (opening.length) {
        await Promise.race([Promise.all(opening.map((a) => a.finished.catch(() => {}))), new Promise((r) => setTimeout(r, 800))]);
        if (seq !== fitSeq) return;
      }
    }
    const content = settingsContentHeight();
    if (view === 'home' && typeof learnFullMenuChrome === 'function') learnFullMenuChrome(content); // next open sizes exactly
    const want = Math.max(PANEL_H, content + (typeof extra === 'number' ? extra : 0));
    const h = await api.panelHeight(want);
    if (seq === fitSeq) island.style.setProperty('--panel-h', `${h}px`);
    return;
  }
  island.style.removeProperty('--panel-h');
  if (api.panelHeight) shrinkTimer = setTimeout(() => { if (seq === fitSeq) api.panelHeight(PANEL_H); }, 650);
}
// bottom-right hint: [Ctrl+Alt+T] Abre e Fecha (Esc still goes back from a card; it just isn't shown, to save room)
function renderHint() {
  const el = document.getElementById('tabsHint');
  if (!el) return;
  const key = document.createElement('kbd');
  key.className = 'key';
  key.textContent = (typeof shortcutLabel === 'function' && shortcutLabel('toggle')) || 'Ctrl+Alt+H'; // shortcuts-view.js
  el.replaceChildren(key, ' Abre e Fecha');
}
function setView(v) {
  if (expanded && v !== view && guardUnsavedCust(() => setView(v))) return;
  hideCustModal();
  view = v;
  island.dataset.view = v;
  if (typeof updateCompactWidth === 'function') updateCompactWidth();
  if (v === 'home') renderHome(true); // coming back to the start screen: it may pick another big card
  renderHint();
  renderBarTitle();
  if (isDetail(v)) renderDetail();
  if (isDetail(v) && expanded) markSeen();
  fitPanel();
}

let hovering = false;
let autoOpened = false; // panel opened by a permission request, not by you
island.addEventListener('mouseenter', (e) => {
  hovering = true;
  autoOpened = false;
  api.setInteractive(true);
  clearTimeout(hoverTimer);
  hoverTimer = null;
  hoverOpen(e);
});
// Hovering opens the panel (the eyes too: pressing on them before it opens starts a drag instead, drag.js).
function hoverOpen(e) {
  if (expanded || drag) return;
  // the Bluetooth list (Ctrl+Alt+B) is showing: the mouse may be going to its buttons, so only a click on the
  // notch (the eyes) opens Hawk (devices.js)
  if (island.classList.contains('bt-peeking')) return;
  if (island.classList.contains('water-due') || island.classList.contains('update-due')) return; // the water reminder's / the update notice's buttons are there (water.js, update.js)
  if (!hoverTimer) hoverTimer = setTimeout(() => { hoverTimer = null; if (hovering && !drag) setExpanded(true); }, 120);
}
island.addEventListener('pointermove', (e) => { if (hovering) hoverOpen(e); });
island.addEventListener('mouseleave', () => {
  hovering = false;
  if (drag) return; // the window trails the cursor while dragging; keep capturing the mouse
  api.setInteractive(false);
  clearTimeout(hoverTimer);
  hoverTimer = null;
  // closes 0.7 s later, unless the mouse came back (or it got pinned / the colour dialog opened meanwhile)
  if (!pinned && !pickingColor) setTimeout(() => { if (!hovering && !pinned && !pickingColor && !drag) setExpanded(false); }, 700);
});
$('notch').addEventListener('click', () => {
  pinned = true;
  setExpanded(true);
});
api.onToggle(() => {
  // Ctrl+Alt+T goes straight to what needs you, when the panel is closed:
  //   Claude needs you (permission / alternatives / waiting) -> the Claude screen with its buttons
  //   WhatsApp message (green eyes, right one winking)     -> that chat in the WhatsApp window, suggestion ready
  //   Claude finished (blue / green happy eyes)            -> the reply window (last answer + next task)
  if (!expanded) {
    const st = claude.aggregate();
    const s = claude.focus();
    if (st === 'attention') {
      pinned = true;
      setView('claude');
      setExpanded(true);
      api.focus(true);
      return;
    }
    // Antigravity asks something (and Claude does not): its screen, with the question
    if (agOn() && ag.aggregate() === 'attention') {
      pinned = true;
      setView('antigravity');
      setExpanded(true);
      api.focus(true);
      return;
    }
    // WhatsApp message waiting (green eyes, winking): that chat, with the suggested reply
    if ($('island').classList.contains('wa-msgs')) { api.openWhatsApp({ reply: true }); return; }
    if ((st === 'done' || st === 'seen') && s && s.finished) {
      api.openReply(s.id);
      markSeen('claude'); // you looked: blue turns green and fades as usual
      return;
    }
    // Antigravity finished (and Claude did not): its screen with "Ver resposta" (opening it counts as looking)
    if (agOn() && ag.aggregate() === 'done') {
      pinned = true;
      setView('antigravity');
      setExpanded(true);
      api.focus(true);
      return;
    }
    // GPT Codex asks or finished (and nothing above): its screen (gpt-card.js)
    if (gptOn() && ['attention', 'done'].includes(gpt.aggregate())) {
      pinned = true;
      setView('codex');
      setExpanded(true);
      api.focus(true);
      return;
    }
  }
  if (expanded) { setExpanded(false); return; } // Ctrl+Alt+T always closes an open panel
  // nothing pending: open on the home screen in keyboard mode, with keyboard focus for T / Y / U / Esc
  pinned = true;
  keyboardMode = true;
  setView('home');
  setExpanded(true);
  api.focus(true);
});

// R / T / Y / U -> Início / Claude / Antigravity / Música (only tabs that are shown); I -> WhatsApp window;
// O -> Conversor MarkItDown (a window of its own: the panel closes); P -> Temporizador; G -> Apps (full menu)
const CARD_KEYS = { r: 'home', t: 'claude', y: 'antigravity', u: 'music' };
const OPEN_KEYS = { o: 'markdown' };
function openWindow(which) {
  setExpanded(false);
  if (which === 'markdown') api.openMarkdown();
}
document.querySelectorAll('.tab[data-open]').forEach((b) => b.addEventListener('click', () => openWindow(b.dataset.open)));
const MUSIC_KEYS = {}; // filled in next to the music controls
const BAR_MEDIA_KEYS = {}; // A / S / D for the top-bar controls, same place
const cardShown = (v) => (v === 'claude' ? !document.body.classList.contains('no-claude') && !document.body.classList.contains('svc-off-claude')
  : v === 'antigravity' ? !document.body.classList.contains('no-ag') && !document.body.classList.contains('svc-off-antigravity')
  : v === 'codex' ? !document.body.classList.contains('no-gpt') && !document.body.classList.contains('svc-off-chatgpt')
  : v === 'music' ? !document.body.classList.contains('svc-off-music') : true);
document.addEventListener('keydown', (e) => {
  // a field being typed in (the event's target, or the one focused: Buscar gets the focus as Ctrl+F is let go)
  const typing = (e.target.closest && e.target.closest('input, textarea')) || /^(INPUT|TEXTAREA)$/.test((document.activeElement || {}).tagName || '');
  if (e.key === 'Escape') {
    if (expanded && isCustModalOpen()) {
      e.preventDefault();
      resolveCustModal(false);
      return;
    }
    // Trocar atalho do menu rápido: Esc returns to Personalizar atalhos without changing anything
    if (expanded && view === 'quicktab-pick') {
      if (typeof window.closeQuickTabPick === 'function') window.closeQuickTabPick();
      else setView('settings');
      return;
    }
    // Tamanho / Personalizar / Cores do menu / Olhos screen: Esc = Cancelar, back to Ajustes (in any mode)
    if (expanded && (view === 'size' || view === 'colors' || view === 'menucolors' || view === 'eyes')) { setView('settings'); return; }
    // Kit Desenvolvedor screen: Esc returns to previous screen (or Início)
    if (expanded && view === 'devkit') {
      if (typeof window.closeDevkitView === 'function') window.closeDevkitView();
      else setView('home');
      return;
    }
    // Atalhos with a previous screen: Esc returns to that screen (including a service sub-screen in Ajustes)
    if (expanded && view === 'keys' && typeof window.hasPrevForKeys === 'function' && window.hasPrevForKeys()) {
      window.goBackFromKeys();
      return;
    }
    // Ajustes sub-screen open: Esc returns to the Ajustes card grid
    if (expanded && view === 'settings' && typeof window.getSettingsSub === 'function' && window.getSettingsSub()) {
      window.closeSettingsSub(true);
      return;
    }
    // Ajustes card grid with a previous screen: Esc returns to where Hawk was before Ajustes
    if (expanded && view === 'settings' && typeof window.hasPrevForSettings === 'function' && window.hasPrevForSettings()) {
      window.goBackFromSettings();
      return;
    }
    // Notas ("Nova nota") screen: Esc returns to previous screen (or closes if opened directly)
    if (expanded && view === 'notes') {
      if (typeof window.closeNotesView === 'function') window.closeNotesView();
      else setExpanded(false);
      return;
    }
    // keyboard mode (opened by Ctrl+Alt+T): Esc leaves a card (or Ajustes) back to the home screen; on the
    // home screen it closes the panel, like Ctrl+Alt+T again
    if (keyboardMode && expanded && view !== 'home') { setView('home'); return; }
    setExpanded(false);
    return;
  }
  if (expanded && !typing && !e.ctrlKey && !e.altKey && !e.metaKey) {
    const k = e.key.toLowerCase();
    // Música open: A / S / D = anterior / tocar-pausar / próxima, K / L = volume − / +
    if (view === 'music' && MUSIC_KEYS[k]) { e.preventDefault(); MUSIC_KEYS[k](); return; }
    // any other screen: A / S / D work too, through the controls in the top bar
    if (BAR_MEDIA_KEYS[k] && island.classList.contains('has-media') && !document.body.classList.contains('svc-off-music')) { e.preventDefault(); BAR_MEDIA_KEYS[k](); return; }
    // Claude / Antigravity open: K = Ver resposta (only while the button is shown)
    if (k === 'k' && isDetail(view)) {
      e.preventDefault();
      if (!$('cdReply').hidden) $('cdReplyBtn').click();
      return;
    }
  }
  if (!keyboardMode || !expanded || typing || e.ctrlKey || e.altKey || e.metaKey) return;
  const k = e.key.toLowerCase();
  if (k === 'r') {
    if (typeof leaveApps === 'function') leaveApps();
    e.preventDefault();
    setView('home');
    return;
  }
  if (k === 'g' && typeof toggleApps === 'function') { e.preventDefault(); toggleApps(); return; }
  if (['t', 'y', 'u', 'i', 'o', 'p'].includes(k) && typeof window.runQuickTabKey === 'function') {
    if (window.runQuickTabKey(k)) e.preventDefault();
    return;
  }
  if (k === 'i' && !document.body.classList.contains('no-wa') && !document.body.classList.contains('svc-off-whatsapp')) { e.preventDefault(); api.openWhatsApp(); return; }
  if (k === 'p' && !document.body.classList.contains('svc-off-timer')) { e.preventDefault(); openTimerView(); return; }
  if (OPEN_KEYS[k] && !document.body.classList.contains('svc-off-markitdown')) { e.preventDefault(); openWindow(OPEN_KEYS[k]); return; }
  const target = CARD_KEYS[k];
  if (target && cardShown(target)) { e.preventDefault(); setView(target); }
});
document.addEventListener('pointerdown', (e) => {
  if (expanded && !island.contains(e.target) && !pickingColor && !drag) setExpanded(false);
});
window.addEventListener('blur', () => {
  if (expanded && !pickingColor && !drag && isCustDirty()) setExpanded(false);
});
