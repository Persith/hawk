/* Hawk panel (src/renderer): Music card and screen: what plays, controls, seek, volume, settings applied to the page. */
// ---------------------------------------------------------------- music
let media = { present: false };
let musicAnim = true; // menu option 'Animação da música'
let musicPeek = true; // menu option 'Mostrar música ao trocar'
function updateCompactWidth() {
  const b = document.body.classList;
  const cards = (!b.contains('svc-off-music') ? 1 : 0)
    + (!b.contains('no-claude') && !b.contains('svc-off-claude') ? 1 : 0)
    + (!b.contains('no-ag') && !b.contains('svc-off-antigravity') ? 1 : 0)
    + (!b.contains('no-wa') && !b.contains('svc-off-whatsapp') ? 1 : 0)
    + (!b.contains('no-gpt') && !b.contains('svc-off-chatgpt') ? 1 : 0);
  const w = `${456 + Math.max(0, cards - 2) * 144}px`;
  if (typeof compactW !== 'undefined') compactW = w;
  const full = (typeof fmOn === 'function' && fmOn()) || ['settings', 'colors', 'menucolors', 'eyes', 'size', 'keys', 'devkit', 'quicktab-pick'].includes(view);
  document.documentElement.style.setProperty('--panel-w', full ? '744px' : w);
}
window.updateCompactWidth = updateCompactWidth;
api.onSettings((s) => {
  musicAnim = s.musicAnim !== false;
  musicPeek = s.musicPeek !== false;
  if (!musicPeek) endPeek();
  requestAnimationFrame(() => { if (view === 'settings') fitPanel(); }); // rows may show / hide
  document.body.classList.toggle('no-glow', s.glow === false); // option 'Luz em volta'
  document.body.classList.toggle('no-ag', s.antigravity !== true);
  renderEyes(); // Antigravity card on / off changes what the eyes follow
  document.body.classList.toggle('no-claude', s.claude !== true); // 'Conectar ao Claude Code' off: no Claude card or tab
  document.body.classList.toggle('no-wa', s.whatsapp === false);
  document.body.classList.toggle('no-ag-replies', s.agReplies === false); // Antigravity's "Ver resposta" off
  document.body.classList.toggle('no-gpt', s.chatgpt !== true && s.codex !== true); // GPT Codex card (gpt-card.js): Codex hooks or the ChatGPT app
  renderGpt();
  updateCompactWidth();
  document.querySelectorAll('[data-setting]').forEach((el) => {
    const key = el.dataset.setting;
    if (key === 'waSuggest' || key === 'waSuggestAll') {
      el.checked = s.waAiReady === true && s[key] === true;
    } else {
      el.checked = s[key] === true;
    }
  });
  if (typeof window.syncWaAiUi === 'function') window.syncWaAiUi(s);
  applyColors(s);
  applySizes(s);
  renderMusic();
});
let lastArt = null;

function onMedia(m) {
  m = m || { present: false };
  // media.ps1 sends the cover only when the track changes; keep it while the track is the same
  if (!('art' in m) && m.present && m.track === media.track) m.art = media.art;
  const changed = m.title !== media.title || m.playing !== media.playing;
  // K / L just changed the volume: an update read before Windows applied it would make it jump back
  if (Date.now() < volHoldUntil && Number.isFinite(media.volume)) m.volume = media.volume;
  const first = !mediaSeen;
  mediaSeen = true;
  media = m;
  renderMusic();
  if (changed && media.present) flash('musicTile');
  // another song, or play / pause (not the first reading when Hawk starts): show it under the notch
  if (changed && media.present && !first) peekMusic();
  else if (island.classList.contains('peeking')) renderPeek(); // the cover often arrives a moment later
}

// ---------------------------------------------------------------- "Mostrar música ao trocar"
let mediaSeen = false;
let peekTimer = null;
const PEEK_MS = 3500;
function renderPeek() {
  $('peekTitle').textContent = media.title || 'Desconhecido';
  $('peekArtist').textContent = media.artist || appName(media.app);
  $('peekState').classList.toggle('is-playing', !!media.playing);
  const art = $('peekArt');
  art.style.backgroundImage = media.art ? `url("${media.art}")` : '';
  art.classList.toggle('has-art', !!media.art);
  const v = Number.isFinite(media.volume) ? Math.round(media.volume * 100) : null;
  $('peekVolFill').style.width = `${v ?? 0}%`;
  $('peekVolPct').textContent = v === null ? '—' : `${v}%`;
}
function peekMusic(withVolume) {
  if (!musicPeek || expanded || !media.present || drag) return;
  if (withVolume) island.classList.add('peek-volume');
  if (typeof endBt === 'function') endBt(); // the Bluetooth devices give way (devices.js)
  renderPeek();
  island.classList.add('peeking');
  clearTimeout(peekTimer);
  peekTimer = setTimeout(endPeek, PEEK_MS);
}
function endPeek() { clearTimeout(peekTimer); island.classList.remove('peeking', 'peek-volume'); }
// Ctrl+Alt+J / K / L with Hawk closed: show it right away (and again when the new song arrives).
// Ctrl+Alt+, / . : Rust already changed the volume; move the bar now (the app's real value follows within a moment)
if (api.onMediaKey) api.onMediaKey((key) => {
  if (key === 'vol-down' || key === 'vol-up') {
    if (Number.isFinite(media.volume)) {
      const v = Math.round(Math.min(1, Math.max(0, media.volume + (key === 'vol-up' ? 0.05 : -0.05))) * 100) / 100;
      media = { ...media, volume: v };
      volHoldUntil = Date.now() + 1500;
      renderVolume();
    }
    peekMusic(true);
    return;
  }
  setTimeout(peekMusic, 350);
});

function appName(id) {
  const s = String(id || '').toLowerCase();
  if (s.includes('spotify')) return 'Spotify';
  if (s.includes('chrome')) return 'Chrome';
  if (s.includes('brave')) return 'Brave';
  if (s.includes('edge')) return 'Edge';
  if (s.includes('firefox')) return 'Firefox';
  if (s.includes('zune') || s.includes('media')) return 'Media Player';
  return id ? baseName(id).replace(/\.exe$/i, '').split('!')[0] : '';
}

function renderMusic() {
  const tile = $('musicTile');
  const on = !!media.present;
  tile.classList.toggle('empty', !on);
  tile.classList.toggle('playing', on && !!media.playing);
  island.classList.toggle('music', musicAnim && on && !!media.playing); // equalizer + glow pulse
  $('barEq').classList.toggle('on', on && !!media.playing);
  $('mdPlay').classList.toggle('is-playing', on && !!media.playing);
  $('barPlay').classList.toggle('is-playing', on && !!media.playing);
  $('tilePlay').classList.toggle('is-playing', on && !!media.playing);
  island.classList.toggle('has-media', on); // top-bar controls (css/tiles.css)

  $('musicBig').textContent = on ? media.title || 'Desconhecido' : 'Sem música';
  $('musicSub').textContent = on ? media.artist || appName(media.app) : 'Toque algo';
  $('mdApp').textContent = on ? `${media.playing ? 'Tocando' : 'Pausado'} · ${appName(media.app)}` : 'Nada tocando';
  $('mdTitle').textContent = on ? media.title || 'Desconhecido' : '—';
  $('mdArtist').textContent = on ? media.artist || '' : '';
  renderTimeline();
  renderVolume();
  renderHome(); // also runs on settings changes (cards turned on / off)

  if (media.art !== lastArt) {
    lastArt = media.art;
    const url = media.art ? `url("${media.art}")` : '';
    [$('tileArt'), $('mdArt')].forEach((el) => {
      el.style.backgroundImage = url;
      el.classList.toggle('has-img', !!url);
      el.textContent = url ? '' : '♪';
    });
    if (media.art) sampleColor(media.art);
    else island.style.setProperty('--m', on ? hashColor(media.title) : '#c2185b');
  }
}

// pick a vivid average colour from the album art for the glow
function sampleColor(src) {
  const img = new Image();
  img.onload = () => {
    const c = $('sampler').getContext('2d', { willReadFrequently: true });
    c.drawImage(img, 0, 0, 12, 12);
    const d = c.getImageData(0, 0, 12, 12).data;
    let best = null;
    let bestScore = -1;
    let r = 0; let g = 0; let b = 0; let n = 0;
    for (let i = 0; i < d.length; i += 4) {
      const [R, G, B] = [d[i], d[i + 1], d[i + 2]];
      const max = Math.max(R, G, B); const min = Math.min(R, G, B);
      const score = (max - min) * (max / 255);
      if (score > bestScore) { bestScore = score; best = [R, G, B]; }
      r += R; g += G; b += B; n += 1;
    }
    const pick = bestScore > 40 ? best : [r / n, g / n, b / n];
    island.style.setProperty('--m', boost(pick));
  };
  img.src = src;
}
function boost([r, g, b]) {
  const max = Math.max(r, g, b, 1);
  const k = 230 / max;
  return `rgb(${Math.round(r * k)}, ${Math.round(g * k)}, ${Math.round(b * k)})`;
}
function hashColor(text) {
  let h = 0;
  for (const ch of String(text || '')) h = (h * 31 + ch.charCodeAt(0)) % 360;
  return `hsl(${h}, 75%, 50%)`;
}

document.querySelectorAll('[data-media]').forEach((b) =>
  b.addEventListener('click', () => mediaCmd(b.dataset.media)));
// ---- timeline (the waveform) + volume
const vol = $('mdVol');
const wave = $('mdWave');
let seeking = false;
let seekTo = 0;
let volDragging = false;
const fill = (el) => el.style.setProperty('--p', `${((el.value - el.min) / ((el.max - el.min) || 1)) * 100}%`);
// The app reports position only on changes (play, pause, seek); add the time played since then.
const mediaPos = () => Math.min(media.duration, Math.max(0,
  media.position + (media.playing ? (Date.now() - media.updated) / 1000 : 0)));
// Windows doesn't give the song's real waveform: the bars are drawn from the track's name (the same track,
// the same shape), louder in the middle like most songs. They only show where you are and let you jump.
const WAVE_BARS = 72;
let waveKey = null;
function buildWave() {
  const key = `${media.title || ''}|${media.artist || ''}`;
  if (key === waveKey) return;
  waveKey = key;
  let s = 7;
  for (const ch of key) s = (s * 31 + ch.charCodeAt(0)) % 233280;
  const rnd = () => { s = (s * 9301 + 49297) % 233280; return s / 233280; };
  wave.replaceChildren(...Array.from({ length: WAVE_BARS }, (_, k) => {
    const i = document.createElement('i');
    const env = 0.35 + 0.65 * Math.sin((Math.PI * (k + 4)) / (WAVE_BARS + 8));
    i.style.height = `${Math.round(18 + 82 * env * (0.45 + 0.55 * rnd()))}%`;
    return i;
  }));
}
function renderTimeline() {
  const has = media.present && media.duration > 0;
  $('mdTimeline').classList.toggle('off', !has);
  if (!has) return;
  buildWave();
  wave.classList.toggle('no-seek', !media.canSeek);
  const pos = seeking ? seekTo : mediaPos();
  const lit = Math.round((pos / media.duration) * WAVE_BARS);
  [...wave.children].forEach((b, k) => b.classList.toggle('on', k < lit));
  wave.setAttribute('aria-valuenow', String(Math.round(pos)));
  $('mdPos').textContent = fmt(pos * 1000);
  $('mdDur').textContent = fmt(media.duration * 1000);
}
// click or drag on the waveform to jump; the app only gets the new position when you let go
wave.addEventListener('pointerdown', (e) => {
  if (!media.present || !media.canSeek || !(media.duration > 0)) return;
  const at = (ev) => {
    const r = wave.getBoundingClientRect();
    seekTo = Math.max(0, Math.min(1, (ev.clientX - r.left) / r.width)) * media.duration;
    renderTimeline();
  };
  seeking = true;
  wave.setPointerCapture(e.pointerId);
  at(e);
  wave.onpointermove = at;
  wave.onpointerup = () => {
    wave.onpointermove = null;
    wave.onpointerup = null;
    seeking = false;
    api.media('seek', seekTo);
    media = { ...media, position: seekTo, updated: Date.now() };
    renderTimeline();
  };
});
vol.addEventListener('input', () => { volDragging = true; fill(vol); api.media('volume', Number(vol.value)); });
vol.addEventListener('change', () => { volDragging = false; });
// The playing app's own volume (its slider in the Windows volume mixer). Missing when the app has no
// audio session we can match (e.g. Firefox): the slider is then disabled.
function renderVolume() {
  const has = Number.isFinite(media.volume);
  vol.disabled = !has;
  vol.title = has ? '' : 'Este app não permite ajustar o volume pelo Hawk';
  if (volDragging || !has) return;
  vol.value = media.volume;
  fill(vol);
}

// keys of the Música screen (see the keydown handler at the top)
let volHoldUntil = 0;
function nudgeVolume(delta) {
  if (!Number.isFinite(media.volume)) return;
  const v = Math.round(Math.min(1, Math.max(0, media.volume + delta)) * 100) / 100;
  media = { ...media, volume: v };
  volHoldUntil = Date.now() + 1500;
  renderVolume();
  api.media('volume', v);
}
const pressKey = (sel) => { const k = document.querySelector(sel); if (k) { k.classList.remove('hit'); void k.offsetWidth; k.classList.add('hit'); } };
Object.assign(MUSIC_KEYS, {
  a: () => { pressKey('.md-mid .md-ctl:nth-child(1) .key'); mediaCmd('prev'); },
  s: () => { pressKey('.md-mid .md-ctl:nth-child(2) .key'); mediaCmd('toggle'); },
  d: () => { pressKey('.md-mid .md-ctl:nth-child(3) .key'); mediaCmd('next'); },
  k: () => { pressKey('.md-vol-keys .key:first-child'); nudgeVolume(-0.05); },
  l: () => { pressKey('.md-vol-keys .key:last-child'); nudgeVolume(0.05); },
});
Object.assign(BAR_MEDIA_KEYS, {
  a: () => mediaCmd('prev'),
  s: () => mediaCmd('toggle'),
  d: () => mediaCmd('next'),
});

function mediaCmd(action) {
  if (action === 'toggle' && media.present) { media = { ...media, playing: !media.playing }; renderMusic(); }
  api.media(action);
}
