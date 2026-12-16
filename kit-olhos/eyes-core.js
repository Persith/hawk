/* Hawk · olhos personalizados: o núcleo que liga os temas ao notch.
   NÃO mude a API deste arquivo sem anotar em MUDANCAS.md (ele vai para o Hawk do jeito que estiver aqui).

   Como funciona
   - O Hawk (ou o lab.html) liga classes e atributos no #island conforme o que está acontecendo. Este núcleo lê
     esses sinais, monta um ESTADO único, e repassa para o tema ativo.
   - Cada tema se registra com HawkEyes.register({...}) e recebe os dois elementos .eye do notch para desenhar
     dentro deles. O núcleo cuida de: qual tema está ativo, o atributo body[data-eyes], a classe body.eyes-custom
     (desliga o visual padrão), o mouse (look), os eventos (notify, done, mic, music, shake) e de parar tudo
     quando o notch está escondido (painel aberto, lembrete de água).

   Contrato de um tema (veja eyes/_modelo/theme.js):
     HawkEyes.register({
       id: 'cyber',                 // nome da pasta em eyes/, sem acento
       name: 'Cyberpunk / HUD Tático', // como aparece em Personalizar
       colorable: false,            // true só no padrão e no Banguela: aí "Cor dos olhos" vale
       look: 'translate',           // 'translate': o núcleo move o .eye inteiro atrás do mouse (como o padrão)
                                    // 'custom': o tema usa ctx.look / --look-x --look-y e move o que quiser
       mount(eyes, ctx) {           // eyes = [esquerdo, direito] (.eye); ctx = abaixo. Monte o DOM aqui.
         return {
           update(state, prev) {},  // o estado mudou (só quando muda)
           look(l) {},              // o mouse mexeu: { x, y } de -1 a 1, dist (px), speed (px/s)
           event(name, data) {},    // 'notify' | 'done' | 'mic' | 'music' | 'shake' | 'offline' | 'online'
           frame(t, dt) {},         // opcional: chamado a cada quadro (requestAnimationFrame) SÓ se existir e
                                    // SÓ enquanto o notch está visível. Prefira CSS; use isto só se precisar.
           destroy() {},            // tirou o tema: desfaça tudo que criou (DOM, timers, listeners)
         };
       },
     });

   ESTADO (state) que todo tema recebe, sempre completo:
     mood        'idle' | 'working' | 'attention' | 'done' | 'seen'   (Claude e Antigravity juntos)
     alert       null | 'battery' | 'timer' | 'whatsapp'              (já na ordem de prioridade do Hawk)
     picking     null | '#rrggbb'   Coletor de Cor: os olhos mostram a cor sob o mouse / a cor copiada
     scared      bool    sendo arrastado (pendurado na corda): medo
     hidden      bool    notch escondido (painel aberto ou lembrete de água): não anime nada
     micMuted    bool
     music       bool    tem música tocando
     edge        'top' | 'bottom'
     glow        bool    "Luz em volta" ligado
     light       bool    painel claro (fundo claro: use cores escuras)
     eyeColor    '#rrggbb'  (só use se colorable: true)
     glintColor  '#rrggbb'  (idem)
     online      bool    internet (navigator.onLine)
     cpuBusy     bool    ┐ o Hawk ainda não mede estes três: chegam sempre false / 0 / null por enquanto.
     focus       bool    │ No lab dá para simular. Faça o tema funcionar com e sem eles.
     idleSeconds number  ┘ (segundos sem mexer no PC)
     audioLevel  null | 0..1   graves da música: null = o Hawk não mediu (use um pulso sintético quando music)
*/
(() => {
  const themes = new Map();
  let active = null;      // { theme, api }
  let state = null;
  let raf = 0, lastT = 0;
  const island = document.getElementById('island');
  const eyesEls = () => [...document.querySelectorAll('#island .notch .eye')];
  // the extras the Hawk does not measure yet (the lab sets them; the Hawk will, later)
  const extras = { cpuBusy: false, focus: false, idleSeconds: 0, audioLevel: null };

  const has = (c) => island.classList.contains(c);
  const cssVar = (name, fallback) => (getComputedStyle(island).getPropertyValue(name).trim() || fallback);

  function readState() {
    const claude = island.dataset.claude || 'idle';
    let alert = null;
    if (has('bt-alert')) alert = 'battery';
    else if (has('timer-done')) alert = 'timer';
    else if (has('wa-msgs') && claude !== 'attention') alert = 'whatsapp';
    const picking = has('picking') || has('eye-hold') ? (island.style.getPropertyValue('--eye').trim() || cssVar('--eye', '#ffffff')) : null;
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
      light: document.body.classList.contains('light-panel'),
      eyeColor: cssVar('--eye', '#e9f7ff'),
      glintColor: cssVar('--glint', '#ffffff'),
      online: navigator.onLine !== false,
      ...extras,
    };
  }
  const same = (a, b) => a && b && Object.keys(a).every((k) => a[k] === b[k]);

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
    const next = readState();
    if (same(state, next)) return;
    const prev = state;
    state = next;
    if (!active) return;
    active.api.update && active.api.update(next, prev);
    eventsBetween(prev, next).forEach(([n, d]) => active.api.event && active.api.event(n, d));
    loop();
  }

  // ---- the mouse: where it is from the notch's centre (-1..1), how far, how fast; a fast shake is an event
  let lastMouse = null, shakeScore = 0, lastDir = 0;
  function onMouse(px, py) {
    const n = document.querySelector('#island .notch');
    if (!n) return;
    const r = n.getBoundingClientRect();
    const dx = px - (r.left + r.width / 2), dy = py - (r.top + r.height / 2);
    const dist = Math.hypot(dx, dy) || 1;
    const k = Math.min(1, dist / 180); // full look from 180 px away, eased in nearer (like the default eyes)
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
    const look = { x: (dx / dist) * k, y: (dy / dist) * k, dist, speed };
    n.style.setProperty('--look-x', look.x.toFixed(3));
    n.style.setProperty('--look-y', look.y.toFixed(3));
    if (!active) return;
    if (active.theme.look !== 'custom') {
      // like the default: the whole eye shifts toward the mouse, as far as the eye's size allows
      const eh = parseFloat(getComputedStyle(eyesEls()[0] || n).height) || 14;
      const v = `${(look.x * eh * 0.34).toFixed(1)}px ${(look.y * eh * 0.26).toFixed(1)}px`;
      eyesEls().forEach((e) => { e.style.translate = v; });
    }
    active.api.look && active.api.look(look);
    if (shakeScore >= 3) { shakeScore = 0; active.api.event && active.api.event('shake', { speed }); }
    loop();
  }

  // ---- the frame loop: only for a theme with frame(), only while the notch shows and the page is visible
  function loop() {
    if (raf || !active || !active.api.frame || !state || state.hidden || document.hidden) return;
    lastT = performance.now();
    const step = (t) => {
      raf = 0;
      if (!active || !active.api.frame || state.hidden || document.hidden) return;
      const dt = Math.min(0.05, (t - lastT) / 1000);
      lastT = t;
      active.api.frame(t, dt);
      raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);
  }

  function setTheme(id) {
    const theme = themes.get(id) || themes.get('padrao');
    if (active && active.theme === theme) return;
    if (active) { try { active.api.destroy && active.api.destroy(); } catch (e) { console.error(e); } }
    cancelAnimationFrame(raf); raf = 0;
    eyesEls().forEach((e) => { e.replaceChildren(); e.removeAttribute('style'); });
    document.body.dataset.eyes = theme.id;
    document.body.classList.toggle('eyes-custom', theme.id !== 'padrao');
    document.body.classList.toggle('eyes-colorable', !!theme.colorable);
    state = readState();
    active = { theme, api: theme.mount(eyesEls(), { get state() { return state; } }) || {} };
    active.api.update && active.api.update(state, null);
    loop();
  }

  window.HawkEyes = {
    register(theme) { themes.set(theme.id, theme); },
    list: () => [...themes.values()].map((t) => ({ id: t.id, name: t.name, colorable: !!t.colorable })),
    setTheme,
    get current() { return active ? active.theme.id : null; },
    // the Hawk (later) and the lab feed these
    setExtras(x) { Object.assign(extras, x); refresh(); },
    mouse: onMouse,
    // the lab's buttons: fire an event by hand ('shake', 'notify'...)
    emit(name, data) { if (active && active.api.event) active.api.event(name, data || {}); loop(); },
    refresh,
  };

  new MutationObserver(refresh).observe(island, { attributes: true, attributeFilter: ['class', 'data-claude', 'style'] });
  new MutationObserver(refresh).observe(document.body, { attributes: true, attributeFilter: ['class', 'data-edge'] });
  addEventListener('online', refresh);
  addEventListener('offline', refresh);
  document.addEventListener('visibilitychange', () => { if (!document.hidden) loop(); });
})();
