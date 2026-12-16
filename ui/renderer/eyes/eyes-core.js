/* Hawk · os estilos dos olhos (Ajustes → Aparência → "Alterar estilo dos olhos do Hawk", eyes-view.js).
   O núcleo do kit-olhos (kit-olhos/eyes-core.js, a mesma API e o mesmo contrato dos temas, veja o LEIA-ME de lá),
   com duas diferenças no Hawk:
   - Espelhos: as prévias do painel (Tamanho, Personalizar e a tela dos olhos) também mostram o estilo ativo.
     Cada uma recebe a sua própria cópia do tema (mount nos .eye dela), sempre "parado" e visível, com a cor que
     a prévia mostra (--eye / --glint dela) e o mouse medido a partir dela. HawkEyes.mirror(caixa) liga uma.
   - O olho padrão segue o mouse pelo drag.js (que já sabe o alcance certo no notch); aqui o núcleo só move os
     .eye dos estilos com look 'translate'.

   Estado, eventos e regras: os mesmos do kit (kit-olhos/eyes-core.js e kit-olhos/LEIA-ME.md). */
(() => {
  const themes = new Map();
  // styles that turn the notch into a head (css/themed-notch.css). None today: every style sits on the normal notch.
  const THEMED_NOTCHES = new Set([]);
  let active = null;      // { theme, api } no notch de verdade
  let savedThemeId = 'padrao';
  let clockMode = false;
  let state = null;
  let raf = 0, lastT = 0;
  const island = document.getElementById('island');
  const eyesEls = () => [...document.querySelectorAll('#island .notch .eye')];
  // the extras the Hawk does not measure yet (always false / 0 / null for now)
  const extras = { cpuBusy: false, focus: false, idleSeconds: 0, audioLevel: null };
  // the previews: box -> { api, state, eyes }
  const mirrors = new Map();

  const has = (c) => island.classList.contains(c);
  const cssVar = (el, name, fallback) => (getComputedStyle(el).getPropertyValue(name).trim() || fallback);

  // "Cor dos olhos": the Hawk's defaults (dark / light panel) mean "not chosen", so a style with its own default palette keeps it
  const DEFAULT_EYE_COLORS = ['#e9f7ff', '#1f2a3a'];
  const DEFAULT_GLINT_COLORS = ['#ffffff', '#fff'];
  const userEyeColor = (s) => {
    const c = String((s && s.eyeColor) || '').trim().toLowerCase();
    return c && !DEFAULT_EYE_COLORS.includes(c) ? c : '';
  };
  const userGlintColor = (s) => {
    const c = String((s && s.glintColor) || '').trim().toLowerCase();
    return c && !DEFAULT_GLINT_COLORS.includes(c) ? c : '';
  };
  const capsOf = (theme) => {
    if (!theme) return { color: true, glint: true, colorable: true };
    const color = typeof theme.color === 'boolean' ? theme.color : !!theme.colorable;
    const glint = typeof theme.glint === 'boolean' ? theme.glint : !!theme.colorable;
    return { color, glint, colorable: color || glint };
  };
  const syncUserVars = (eyes, s) => {
    const uc = userEyeColor(s);
    const ug = userGlintColor(s);
    eyes.forEach((e) => {
      if (uc) e.style.setProperty('--user-eye', uc); else e.style.removeProperty('--user-eye');
      if (ug) e.style.setProperty('--user-glint', ug); else e.style.removeProperty('--user-glint');
    });
  };

  function readState() {
    const claude = island.dataset.claude || 'idle';
    let alert = null;
    if (has('bt-alert')) alert = 'battery';
    else if (has('timer-done')) alert = 'timer';
    else if (has('wa-msgs') && claude !== 'attention') alert = 'whatsapp';
    const picking = has('picking') || has('eye-hold') ? (island.style.getPropertyValue('--eye').trim() || cssVar(island, '--eye', '#ffffff')) : null;
    return {
      mood: ['idle', 'working', 'attention', 'done', 'seen'].includes(claude) ? claude : 'idle',
      alert,
      picking,
      scared: has('dragging'),
      hidden: has('expanded') || has('water-due'),
      micMuted: has('mic-muted'),
      music: has('music'),
      edge: document.body.dataset.edge === 'bottom' ? 'bottom' : 'top',
      glow: !document.body.classList.contains('no-glow'),
      light: document.body.classList.contains('light-notch'),
      eyeColor: cssVar(island, '--eye', '#e9f7ff'),
      glintColor: cssVar(island, '--glint', '#ffffff'),
      online: navigator.onLine !== false,
      ...extras,
    };
  }
  // a preview: the eyes at rest, shown, in the preview's own colours
  function mirrorState(box) {
    const light = box.classList.contains('light');
    return {
      ...readState(),
      mood: 'idle', alert: null, picking: null, scared: false, hidden: false, micMuted: false, music: false, edge: 'top',
      light,
      eyeColor: cssVar(box, '--eye', light ? '#1f2a3a' : '#e9f7ff'),
      glintColor: cssVar(box, '--glint', '#ffffff'),
    };
  }
  const same = (a, b) => a && b && Object.keys(a).every((k) => a[k] === b[k]);
  // a preview shows only on its own screen of the open panel (the screens are all there, faded out)
  const shown = (box) => {
    const v = box.closest('.view');
    return has('expanded') && !!v && v.dataset.view === island.dataset.view;
  };

  // the events, from what changed between two states
  function eventsBetween(prev, next) {
    const out = [];
    if (!prev) return out;
    if (next.alert && next.alert !== prev.alert) out.push(['notify', { kind: next.alert }]);
    if (next.mood === 'attention' && prev.mood !== 'attention') out.push(['notify', { kind: 'attention' }]);
    if (next.mood === 'done' && prev.mood !== 'done') out.push(['done', {}]);
    if (next.micMuted !== prev.micMuted) out.push(['mic', { muted: next.micMuted }]);
    if (next.music !== prev.music) out.push(['music', { playing: next.music }]);
    if (next.online !== prev.online) out.push([next.online ? 'online' : 'offline', {}]);
    return out;
  }

  function refresh() {
    if (clockMode) return;
    const next = readState();
    if (!same(state, next)) {
      const prev = state;
      state = next;
      if (active) {
        syncUserVars(eyesEls(), next);
        active.api.update && active.api.update(next, prev);
        eventsBetween(prev, next).forEach(([n, d]) => active.api.event && active.api.event(n, d));
      }
    }
    mirrors.forEach((m, box) => refreshMirror(box));
    loop();
  }
  function refreshMirror(box) {
    const m = mirrors.get(box);
    if (!m || !m.api) return;
    const next = mirrorState(box);
    if (same(m.state, next)) return;
    const prev = m.state;
    m.state = next;
    syncUserVars(m.eyes, next);
    m.api.update && m.api.update(next, prev);
  }

  // ---- the mouse: where it is from the eyes' centre (-1..1), how far, how fast; a fast shake is an event
  let lastMouse = null, shakeScore = 0, lastDir = 0;
  function lookFrom(el, px, py) {
    const r = el.getBoundingClientRect();
    const dx = px - (r.left + r.width / 2), dy = py - (r.top + r.height / 2);
    const dist = Math.hypot(dx, dy) || 1;
    const k = Math.min(1, dist / 180); // full look from 180 px away, eased in nearer (like the default eyes)
    return { x: (dx / dist) * k, y: (dy / dist) * k, dist };
  }
  // main: the notch itself (there the default eyes move by drag.js)
  function lookAt(theme, api, row, eyes, look, main) {
    row.style.setProperty('--look-x', look.x.toFixed(3));
    row.style.setProperty('--look-y', look.y.toFixed(3));
    if (theme.look !== 'custom' && !(main && theme.id === 'padrao')) {
      const eh = parseFloat(getComputedStyle(eyes[0] || row).height) || 14;
      const v = `${(look.x * eh * 0.34).toFixed(1)}px ${(look.y * eh * 0.26).toFixed(1)}px`;
      eyes.forEach((e) => { e.style.translate = v; });
    }
    api && api.look && api.look(look);
  }
  // the notch's eyes (drag.js, from the cursor Rust sends; null = "Olhos seguem o mouse" off)
  function onMouse(px, py) {
    if (clockMode) return;
    const n = document.querySelector('#island .notch');
    if (!n || !active) return;
    if (px == null) { lookAt(active.theme, active.api, n, eyesEls(), { x: 0, y: 0, dist: 999, speed: 0 }, true); return; }
    const now = performance.now();
    let speed = 0;
    if (lastMouse) {
      const dt = Math.max(1, now - lastMouse.t) / 1000;
      speed = Math.hypot(px - lastMouse.x, py - lastMouse.y) / dt;
      const dir = Math.sign(px - lastMouse.x);
      if (dir && dir !== lastDir && speed > 1200) shakeScore += 1; // a fast change of direction
      if (dir) lastDir = dir;
    }
    lastMouse = { x: px, y: py, t: now };
    shakeScore = Math.max(0, shakeScore - 0.02);
    lookAt(active.theme, active.api, n, eyesEls(), { ...lookFrom(n, px, py), speed }, true);
    if (shakeScore >= 3) { shakeScore = 0; active.api.event && active.api.event('shake', { speed }); }
    loop();
  }
  // the previews follow the mouse inside the panel
  document.addEventListener('mousemove', (e) => {
    if (clockMode || !active) return;
    mirrors.forEach((m, box) => {
      if (!m.api || !shown(box)) return;
      const row = m.eyes[0] && m.eyes[0].parentElement;
      if (row) lookAt(active.theme, m.api, row, m.eyes, { ...lookFrom(row, e.clientX, e.clientY), speed: 0 });
    });
    loop();
  });

  // ---- the frame loop: only for a theme with frame(), only while some eyes show (the notch, or a preview)
  const framers = () => {
    if (clockMode || !active || document.hidden) return [];
    const out = [];
    if (active.api.frame && state && !state.hidden) out.push(active.api);
    mirrors.forEach((m, box) => { if (m.api && m.api.frame && shown(box)) out.push(m.api); });
    return out;
  };
  function loop() {
    if (raf || !framers().length) return;
    lastT = performance.now();
    const step = (t) => {
      raf = 0;
      const list = framers();
      if (!list.length) return;
      const dt = Math.min(0.05, (t - lastT) / 1000);
      lastT = t;
      list.forEach((api) => api.frame(t, dt));
      raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);
  }

  const clearEyes = (eyes) => eyes.forEach((e) => { e.replaceChildren(); e.removeAttribute('style'); e.className = 'eye'; });
  function unmount(api, eyes) {
    if (api) { try { api.destroy && api.destroy(); } catch (e) { console.error(e); } }
    clearEyes(eyes);
  }
  function mountMirror(box) {
    const m = mirrors.get(box);
    if (!m || !active) return;
    unmount(m.api, m.eyes);
    m.eyes = [...box.querySelectorAll('.eye')];
    m.state = mirrorState(box);
    syncUserVars(m.eyes, m.state);
    try {
      m.api = active.theme.mount(m.eyes, { get state() { return m.state; } }) || {};
      m.api.update && m.api.update(m.state, null);
    } catch (e) { console.error(e); m.api = {}; }
  }

  function setTheme(id) {
    const theme = themes.get(id) || themes.get('padrao');
    if (!theme) return;
    savedThemeId = theme.id;
    const caps = capsOf(theme);
    document.body.classList.toggle('eyes-colorable', caps.colorable);
    document.body.classList.toggle('eyes-color', caps.color);
    document.body.classList.toggle('eyes-glint', caps.glint);
    if (clockMode) return;
    if (active && active.theme === theme) return;
    if (active) unmount(active.api, eyesEls());
    mirrors.forEach((m) => { unmount(m.api, m.eyes); m.api = null; });
    cancelAnimationFrame(raf); raf = 0;
    document.body.dataset.eyes = theme.id;
    document.body.classList.toggle('eyes-custom', theme.id !== 'padrao');
    document.body.classList.toggle('themed-notch', THEMED_NOTCHES.has(theme.id));
    state = readState();
    const els = eyesEls();
    syncUserVars(els, state);
    try {
      active = { theme, api: theme.mount(els, { get state() { return state; } }) || {} };
      active.api.update && active.api.update(state, null);
    } catch (e) { console.error(e); active = { theme, api: {} }; }
    mirrors.forEach((m, box) => mountMirror(box));
    loop();
  }

  function setClockMode(on) {
    const next = !!on;
    document.body.classList.toggle('clock-mode', next);
    if (clockMode === next) return;
    clockMode = next;
    if (clockMode) {
      if (active) { unmount(active.api, eyesEls()); active = null; }
      mirrors.forEach((m) => { unmount(m.api, m.eyes); m.api = null; });
      cancelAnimationFrame(raf); raf = 0;
      delete document.body.dataset.eyes;
      document.body.classList.remove('eyes-custom', 'themed-notch');
      const n = document.querySelector('#island .notch');
      if (n) { n.style.removeProperty('--look-x'); n.style.removeProperty('--look-y'); }
    } else {
      setTheme(savedThemeId);
    }
  }

  window.HawkEyes = {
    register(theme) {
      const caps = capsOf(theme);
      theme.color = caps.color;
      theme.glint = caps.glint;
      theme.colorable = caps.colorable;
      themes.set(theme.id, theme);
    },
    list: () => (window.HAWK_EYE_THEMES || [...themes.keys()]).filter((id) => themes.has(id))
      .map((id) => {
        const t = themes.get(id);
        const caps = capsOf(t);
        return { id: t.id, name: t.name, color: caps.color, glint: caps.glint, colorable: caps.colorable };
      }),
    has: (id) => themes.has(id),
    isThemedNotch: (id) => THEMED_NOTCHES.has(id || (active ? active.theme.id : savedThemeId)),
    capabilities: (id) => capsOf(themes.get(id || (active ? active.theme.id : savedThemeId)) || themes.get('padrao')),
    setTheme,
    setClockMode,
    get clockMode() { return clockMode; },
    get current() { return active ? active.theme.id : savedThemeId; },
    get colorable() { return !!(capsOf(themes.get(active ? active.theme.id : savedThemeId)).colorable); },
    get canColor() { return !!(capsOf(themes.get(active ? active.theme.id : savedThemeId)).color); },
    get canGlint() { return !!(capsOf(themes.get(active ? active.theme.id : savedThemeId)).glint); },
    setExtras(x) { Object.assign(extras, x); refresh(); },
    mouse: onMouse,
    emit(name, data) { if (!clockMode && active && active.api.event) { active.api.event(name, data || {}); loop(); } },
    refresh,
    // a preview box (its .eye inside) shows the active style too; its colours are read from it (--eye / --glint)
    mirror(box) {
      if (!box || mirrors.has(box)) return;
      mirrors.set(box, { api: null, state: null, eyes: [] });
      new MutationObserver(() => { if (!clockMode) { refreshMirror(box); loop(); } }).observe(box, { attributes: true, attributeFilter: ['class', 'style'] });
      if (active && !clockMode) mountMirror(box);
    },
  };

  new MutationObserver(refresh).observe(island, { attributes: true, attributeFilter: ['class', 'data-claude', 'style', 'data-view'] });
  new MutationObserver(refresh).observe(document.body, { attributes: true, attributeFilter: ['class', 'data-edge'] });
  new MutationObserver(refresh).observe(document.documentElement, { attributes: true, attributeFilter: ['style'] });
  addEventListener('online', refresh);
  addEventListener('offline', refresh);
  document.addEventListener('visibilitychange', () => { if (!document.hidden) loop(); });
})();
