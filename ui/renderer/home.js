/* Hawk panel (src/renderer): Início "Destaque": what needs you most takes the big card on the left (with its
   detail), the other cards stack small on the right. */
// Big card, most urgent first: Claude asking > Antigravity asking > WhatsApp messages > Claude working >
// Antigravity working > Claude / Antigravity done > music playing; nothing going on: Claude, then the rest.
const BASE_CARDS = ['claudeTile', 'agTile', 'gptTile', 'waTile', 'musicTile'];
const EXTRA_CARDS = ['timerTile', 'notesTile', 'waterTile'];
const HOME_CARDS = [...BASE_CARDS, ...EXTRA_CARDS];
const TILE_SVC = {
  claudeTile: 'claude',
  agTile: 'antigravity',
  gptTile: 'chatgpt',
  waTile: 'whatsapp',
  musicTile: 'music',
  timerTile: 'timer',
  notesTile: 'notes',
  waterTile: 'water',
};

function homeRank(id) {
  if (id === 'claudeTile') return { attention: 0, working: 3, done: 5 }[claude.aggregate()] ?? 8;
  if (id === 'agTile') return { attention: 1, working: 4, done: 6 }[ag.aggregate()] ?? 9;
  if (id === 'gptTile') return { working: 4.5, done: 6.5 }[gpt.aggregate()] ?? 9.5;
  if (id === 'waTile') return waItems.length ? 2 : 11;
  if (id === 'musicTile') return media.present ? (media.playing ? 7 : 10) : 12;
  if (id === 'timerTile') return island.classList.contains('timer-done') ? 1.5 : island.classList.contains('timer-on') ? 6.8 : 13;
  if (id === 'notesTile') return 14;
  return 15; // waterTile
}

const cardOn = (id) => {
  const svc = TILE_SVC[id];
  if (svc && document.body.classList.contains(`svc-off-${svc}`)) return false;
  if (id === 'claudeTile') return !document.body.classList.contains('no-claude');
  if (id === 'agTile') return !document.body.classList.contains('no-ag');
  if (id === 'gptTile') return !document.body.classList.contains('no-gpt');
  if (id === 'waTile') return !document.body.classList.contains('no-wa');
  return true;
};

function readNotesCount() {
  if (typeof window.hawkNotesCount === 'number' && Number.isFinite(window.hawkNotesCount)) return window.hawkNotesCount;
  if (Array.isArray(window.notesList)) return window.notesList.length;
  const pins = $('notePins');
  if (pins && !pins.hidden) {
    const n = pins.querySelectorAll('.note-pin').length || pins.children.length;
    if (n > 0) return n;
  }
  return null;
}

function refreshUtilTiles() {
  const tTile = $('timerTile');
  if (tTile) {
    const done = island.classList.contains('timer-done');
    const on = island.classList.contains('timer-on');
    tTile.classList.toggle('is-on', on || done);
    const left = (($('notchTimer') && $('notchTimer').textContent) || ($('tmLeft') && $('tmLeft').textContent) || '').trim();
    const big = $('timerBig');
    const sub = $('timerSub');
    if (done) {
      if (big) big.textContent = 'Pronto';
      if (sub) sub.textContent = 'Finalizado!';
    } else if (on) {
      if (big) big.textContent = left || 'Ativo';
      if (sub) sub.textContent = 'Tempo restante';
    } else {
      if (big) big.textContent = tTile.classList.contains('hero') ? 'Iniciar' : '';
      if (sub) sub.textContent = 'Pronto para contar';
    }
  }

  const nTile = $('notesTile');
  if (nTile) {
    const count = readNotesCount();
    nTile.classList.toggle('has-notes', !!(count && count > 0));
    const big = $('notesBig');
    const sub = $('notesSub');
    if (count !== null) {
      if (big) big.textContent = String(count);
      if (sub) sub.textContent = count === 1 ? '1 nota' : `${count} notas`;
    } else {
      if (big) big.textContent = nTile.classList.contains('hero') ? 'Notas' : '';
      if (sub) sub.textContent = 'Suas notas';
    }
  }

  const wTile = $('waterTile');
  if (wTile) {
    const raw = (typeof waterSummary === 'function' && waterSummary())
      || ($('waterStatus') && $('waterStatus').textContent.trim())
      || ($('setWaterSub') && $('setWaterSub').textContent.trim())
      || '';
    const active = !!(raw && !/desativad/i.test(raw));
    wTile.classList.toggle('is-on', active);
    const timeMatch = raw.match(/\b\d{1,2}:\d{2}\b/);
    const big = $('waterBig');
    const sub = $('waterSub');
    if (big) big.textContent = timeMatch ? timeMatch[0] : (wTile.classList.contains('hero') ? 'Água' : '');
    if (sub) sub.textContent = active ? raw : 'A cada 1 h';
  }
}

let homeHero = null;
// force: re-pick even with the start screen in view. Without it, cards never move under your mouse:
// a change while you look at the start screen waits for the next time the panel opens.
function renderHome(force) {
  if (!force && expanded && view === 'home' && homeHero) {
    refreshUtilTiles();
    return;
  }
  let shown = [];
  try { shown = BASE_CARDS.filter(cardOn); } catch { return; } // start-up: a card's state not set up yet
  // fewer than 4 cards on: Temporizador, Notas and Água fill the empty places
  for (const id of EXTRA_CARDS) {
    if (shown.length >= 4) break;
    if (cardOn(id)) shown.push(id);
  }

  let hero = shown[0] || null;
  try { hero = shown.slice().sort((a, b) => homeRank(a) - homeRank(b))[0] || null; } catch { /* state not ready: keep order */ }
  homeHero = hero;
  const tiles = document.querySelector('.tiles');
  tiles.classList.toggle('solo', shown.length <= 1);
  tiles.style.setProperty('--rows', String(Math.max(1, shown.length - 1)));
  HOME_CARDS.forEach((id) => {
    const el = $(id);
    if (!el) return;
    const active = shown.includes(id);
    el.hidden = !active;
    el.classList.toggle('hero', active && id === hero);
    el.classList.toggle('mini', active && id !== hero);
  });
  refreshUtilTiles();
  requestAnimationFrame(fitMiniIcons);
}

(() => {
  const t = $('timerTile');
  if (t) t.addEventListener('click', () => {
    if (typeof openTimerView === 'function') openTimerView();
    else { pinned = true; setView('timer'); }
  });
  const n = $('notesTile');
  if (n) n.addEventListener('click', () => {
    if (typeof openNotes === 'function') openNotes();
    else { pinned = true; setView('notes'); }
  });
  const w = $('waterTile');
  if (w) w.addEventListener('click', () => {
    if (typeof openWaterView === 'function') openWaterView();
    else { pinned = true; setView('water'); }
  });
  setInterval(() => {
    if (expanded && view === 'home') refreshUtilTiles();
  }, 1000);
})();

// The small cards share the right column, so each gets shorter as more cards are on (and with a smaller menu).
// Their icon follows the real height, with a margin, instead of a fixed 34px that touches or crosses the edge.
function fitMiniIcons() {
  const tiles = document.querySelector('.tiles');
  const mini = [...document.querySelectorAll('.tiles .tile.mini')].find((t) => t.offsetParent);
  if (!tiles || !mini) return;
  const h = mini.getBoundingClientRect().height;
  if (!h) return;
  const pad = h < 46 ? 5 : 8;
  const size = Math.round(Math.max(18, Math.min(34, h - pad * 2 - 2)));
  tiles.style.setProperty('--mini-pad', `${pad}px`);
  tiles.style.setProperty('--mini-ico', `${size}px`);
  tiles.style.setProperty('--mini-ico-n', String(size));
}
// the panel size changes (Tamanho do Hawk, opening): measure again
if (window.ResizeObserver) new ResizeObserver(() => fitMiniIcons()).observe(document.querySelector('.tiles'));

// the big Claude / Antigravity card: the steps it went through (same as the detail screen)
function renderTileDetail(prefix, s, st) {
  const bars = $(`${prefix}Phases`);
  bars.hidden = !s || !['working', 'done', 'seen'].includes(st);
  [...bars.children].forEach((b, i) => {
    const p = PHASES[i];
    b.classList.toggle('lit', !!(s && ((s.phases && s.phases.has(p)) || st === 'done' || st === 'seen')));
    b.classList.toggle('now', !!(s && st === 'working' && s.phase === p));
  });
}
