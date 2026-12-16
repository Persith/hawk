/* Hawk panel (src/renderer): Sons Ambientes, a background sound while you use the computer.
   - The screen (full menu's card): pick a sound (Chuva, Chuva com trovões, Ondas do mar, Cafeteria, Lareira), then
     "Definir temporizador" (its own wheels, the same as the Temporizador's: setupTimeWheels, timer-view.js; it never
     touches the main Temporizador) or "Tocar continuamente".
   - The sounds are made right here with the Web Audio API (no internet): noise shaped by filters, with drops,
     crackles, waves, clinks, a bell and thunder scheduled at random; only the café's voices are a recording
     (sounds/cafe-vozes.mp3), looped with its ends cross-faded. They never repeat, so there is no seam;
     the steady layers use noise buffers whose ends are cross-faded into a seamless loop.
   - While one plays (or is paused) and Hawk is closed, a mini player sits to the right of the notch (with the
     Banguela: floating beside the head, like its other boxes): play / pause (pauses the timer too), the name,
     the time left (only with a timer) and X (stops it all). */
(() => {
  const SOUNDS = {
    rain: 'Chuva',
    thunder: 'Chuva com trovões',
    waves: 'Ondas do mar',
    cafe: 'Cafeteria',
    fire: 'Lareira',
  };
  const ICONS = {
    rain: '<path d="M7 15.5a4.5 4.5 0 0 1-.5-9A6 6 0 0 1 18 7.5a4 4 0 0 1-.5 8"/><path d="M8 18l-1 2.5M12 18l-1 2.5M16 18l-1 2.5"/>',
    thunder: '<path d="M7 14.5a4.5 4.5 0 0 1-.5-9A6 6 0 0 1 18 6.5a4 4 0 0 1-.5 8"/><path d="M12.5 12l-2.5 4h3.5L11 21"/>',
    waves: '<path d="M2 9c2.5 0 2.5-2 5-2s2.5 2 5 2 2.5-2 5-2 2.5 2 5 2"/><path d="M2 14c2.5 0 2.5-2 5-2s2.5 2 5 2 2.5-2 5-2 2.5 2 5 2"/><path d="M2 19c2.5 0 2.5-2 5-2s2.5 2 5 2 2.5-2 5-2 2.5 2 5 2"/>',
    cafe: '<path d="M4 9h13v5a5 5 0 0 1-5 5H9a5 5 0 0 1-5-5z"/><path d="M17 11h1.5a2.5 2.5 0 0 1 0 5H17"/><path d="M8 3.5c-.8 1 .8 2 0 3M12 3.5c-.8 1 .8 2 0 3"/>',
    fire: '<path d="M12 21c-3.9 0-6.5-2.6-6.5-6 0-3.6 3-5.4 3.5-9 2.3 1.4 3.4 3.4 3.5 5.3 1-1 1.6-2.3 1.7-3.6 2.4 2 4.3 4.4 4.3 7.3 0 3.4-2.6 6-6.5 6z"/><path d="M12 21c-1.6 0-2.7-1.1-2.7-2.6 0-1.7 1.6-2.6 2.7-4.4 1.1 1.8 2.7 2.7 2.7 4.4 0 1.5-1.1 2.6-2.7 2.6z"/>',
  };
  const svg = (k) => `<svg viewBox="0 0 24 24" aria-hidden="true">${ICONS[k]}</svg>`;

  // ---------------------------------------------------------------- the sound engine
  let ac = null;          // the AudioContext of the sound playing
  let sched = null;       // the scheduler of its random events
  let master = null;      // its volume
  let volume = 0.4;       // 0..1; starts at 40% every time Hawk starts (100% was too loud)
  const FULL = 0.75;      // the master gain at 100%
  function setVolume(v) {
    volume = Math.min(1, Math.max(0, v));
    if (master && ac) master.gain.setTargetAtTime(FULL * volume, ac.currentTime, 0.05);
  }
  const rnd = (a, b) => a + Math.random() * (b - a);

  // a noise buffer that loops without a seam: its last 1.5 s are cross-faded (equal power) into its start
  function noise(kind, secs = 12) {
    const sr = ac.sampleRate, n = Math.floor(sr * secs), fade = Math.floor(sr * 1.5);
    const buf = ac.createBuffer(2, n, sr);
    for (let ch = 0; ch < 2; ch++) {
      const d = buf.getChannelData(ch);
      let b0 = 0, b1 = 0, b2 = 0, b3 = 0, b4 = 0, b5 = 0, b6 = 0, last = 0;
      for (let i = 0; i < n; i++) {
        const w = Math.random() * 2 - 1;
        if (kind === 'white') d[i] = w;
        else if (kind === 'pink') {
          b0 = 0.99886 * b0 + w * 0.0555179; b1 = 0.99332 * b1 + w * 0.0750759; b2 = 0.969 * b2 + w * 0.153852;
          b3 = 0.8665 * b3 + w * 0.3104856; b4 = 0.55 * b4 + w * 0.5329522; b5 = -0.7616 * b5 - w * 0.016898;
          d[i] = (b0 + b1 + b2 + b3 + b4 + b5 + b6 + w * 0.5362) * 0.11; b6 = w * 0.115926;
        } else { last = (last + 0.02 * w) / 1.02; d[i] = last * 3.5; } // brown
      }
      for (let i = 0; i < fade; i++) {
        const t = i / fade;
        d[i] = d[i] * Math.sqrt(t) + d[n - fade + i] * Math.sqrt(1 - t);
      }
    }
    buf.loopEnd = (n - fade) / sr;
    return buf;
  }
  const bufs = {};
  const buffer = (kind) => bufs[kind] || (bufs[kind] = noise(kind));
  const bq = (type, f, q = 0.7) => { const b = ac.createBiquadFilter(); b.type = type; b.frequency.value = f; b.Q.value = q; return b; };
  const gain = (v) => { const g = ac.createGain(); g.gain.value = v; return g; };
  const chain = (...n) => { for (let i = 0; i < n.length - 1; i++) n[i].connect(n[i + 1]); return n[n.length - 1]; };
  // a steady layer: a noise looping forever through filters into the mix
  function bed(kind, out, ...filters) {
    const s = ac.createBufferSource();
    s.buffer = buffer(kind); s.loop = true; s.loopStart = 0; s.loopEnd = s.buffer.loopEnd;
    chain(s, ...filters, out);
    s.start(0, rnd(0, s.buffer.loopEnd));
    return s;
  }
  // a short burst of noise (a drop, a crackle, a clink's attack)
  function burst(t, dur, type, f, q, amp, out) {
    const s = ac.createBufferSource();
    s.buffer = buffer('white');
    const g = gain(0);
    chain(s, bq(type, f, q), g, out);
    g.gain.setValueAtTime(0, t);
    g.gain.linearRampToValueAtTime(amp, t + Math.min(0.004, dur / 3));
    g.gain.exponentialRampToValueAtTime(0.0001, t + dur);
    s.start(t, rnd(0, 10));
    s.stop(t + dur + 0.05);
  }
  // random events: each kind has a rate (per second); scheduled 0.4 s ahead every 0.1 s
  function every(rate, fn) { return { rate, fn, next: 0 }; }
  function startScheduler(events) {
    events.forEach((e) => { e.next = ac.currentTime + rnd(0, 1 / e.rate); });
    sched = setInterval(() => {
      if (!ac || ac.state !== 'running') return;
      const until = ac.currentTime + 0.4;
      events.forEach((e) => {
        while (e.next < until) {
          e.fn(Math.max(e.next, ac.currentTime + 0.01));
          e.next += -Math.log(1 - Math.random()) / e.rate; // Poisson: never a pattern
        }
      });
    }, 100);
  }

  function rain(out, heavy = 1) {
    bed('pink', out, bq('highpass', 350), bq('lowpass', 7500), gain(0.32 * heavy));
    bed('brown', out, bq('lowpass', 550), gain(0.42 * heavy));
    return [
      every(28, (t) => burst(t, rnd(0.012, 0.03), 'bandpass', rnd(2400, 7000), 1.1, rnd(0.04, 0.15), out)),
      every(2.2, (t) => burst(t, rnd(0.03, 0.06), 'bandpass', rnd(900, 1900), 1.4, rnd(0.12, 0.24), out)),
    ];
  }
  function thunderClap(t, out) {
    const s = ac.createBufferSource();
    s.buffer = buffer('brown'); s.loop = true; s.loopEnd = s.buffer.loopEnd;
    const lp = bq('lowpass', rnd(140, 220), 0.8), g = gain(0);
    chain(s, lp, g, out);
    const peak = rnd(0.9, 1.5), len = rnd(5, 8);
    g.gain.setValueAtTime(0, t);
    g.gain.linearRampToValueAtTime(peak, t + rnd(0.15, 0.5));
    g.gain.setTargetAtTime(peak * 0.35, t + 0.7, 0.5);
    g.gain.linearRampToValueAtTime(peak * rnd(0.5, 0.8), t + rnd(1.4, 2.2)); // a second roll
    g.gain.setTargetAtTime(0, t + 2.4, len / 4);
    s.start(t, rnd(0, 10));
    s.stop(t + len + 3);
    if (Math.random() < 0.6) burst(t + 0.05, rnd(0.2, 0.4), 'highpass', 900, 0.5, rnd(0.18, 0.32), out); // a near crack
  }
  function waves(out) {
    const lp = bq('lowpass', 500, 0.6), g = gain(0.12);
    bed('brown', out, lp, g);
    const fg = gain(0.0);
    bed('pink', out, bq('highpass', 1300), fg);
    let t0 = 0;
    return [every(0.11, (t) => {                         // one wave every ~9 s
      t = Math.max(t, t0);
      const len = rnd(7, 11), peak = rnd(0.55, 0.95), up = len * rnd(0.35, 0.45);
      g.gain.setTargetAtTime(peak, t, up / 3);
      lp.frequency.setTargetAtTime(rnd(1100, 1700), t, up / 3);
      fg.gain.setTargetAtTime(peak * 0.16, t + up * 0.7, 0.4); // the foam as it breaks
      g.gain.setTargetAtTime(0.1, t + up, (len - up) / 3);
      lp.frequency.setTargetAtTime(420, t + up, (len - up) / 3);
      fg.gain.setTargetAtTime(0, t + up + 0.6, 1.2);
      t0 = t + len * 0.85;
    })];
  }
  // the café's voices: the recording, decoded once per sound, with its last 2 s cross-faded (equal power) into
  // its start, so the loop has no seam
  let crowdFile = null; // the file's bytes, read once
  async function crowdBuffer() {
    try {
      if (!crowdFile) crowdFile = await (await fetch('sounds/cafe-vozes.mp3')).arrayBuffer();
      const buf = await ac.decodeAudioData(crowdFile.slice(0)); // decoding detaches its input: a copy
      const sr = buf.sampleRate, n = buf.length, fade = Math.floor(sr * 2);
      for (let ch = 0; ch < buf.numberOfChannels; ch++) {
        const d = buf.getChannelData(ch);
        for (let i = 0; i < fade; i++) { const t = i / fade; d[i] = d[i] * Math.sqrt(t) + d[n - fade + i] * Math.sqrt(1 - t); }
      }
      buf.loopEnd = (n - fade) / sr;
      return buf;
    } catch (e) { console.error('cafe voices', e); return null; }
  }
  // a room: a short reverb (decaying noise as its impulse), so the café's sounds sit in one space
  function room(secs = 1.4) {
    const sr = ac.sampleRate, n = Math.floor(sr * secs), ir = ac.createBuffer(2, n, sr);
    for (let ch = 0; ch < 2; ch++) {
      const d = ir.getChannelData(ch);
      for (let i = 0; i < n; i++) d[i] = (Math.random() * 2 - 1) * Math.pow(1 - i / n, 3.2);
    }
    const c = ac.createConvolver();
    c.buffer = ir;
    return c;
  }
  // a struck metal or bell: a few inharmonic partials, each fading at its own pace
  function ring(t, f, partials, amp, out) {
    partials.forEach(([k, a, decay]) => {
      const o = ac.createOscillator(), g = gain(0);
      o.frequency.value = f * k;
      chain(o, g, out);
      g.gain.setValueAtTime(0, t);
      g.gain.linearRampToValueAtTime(amp * a, t + 0.002);
      g.gain.exponentialRampToValueAtTime(0.00005, t + decay);
      o.start(t);
      o.stop(t + decay + 0.05);
    });
  }
  // a café: people talking far off (a recording, very low), now and then a spoon on a cup, and
  // once in a while the counter's bell
  function cafe(out) {
    const wet = room();
    const wetGain = gain(0.55);
    chain(wet, wetGain, out);
    const send = (node, dry = 0.6) => { const d = gain(dry); chain(node, d, out); node.connect(wet); };
    bed('brown', out, bq('lowpass', 260), gain(0.16));   // the room's hum
    // the people talking far off: a real recording (sounds/cafe-vozes.mp3, "crowd talking", Freesound /
    // Pixabay), looped without a seam, low and slightly muffled; it fades in once loaded
    const talk = gain(0);
    chain(talk, bq('lowpass', 3200, 0.5), out);
    const mine = ac;
    crowdBuffer().then((buf) => {
      if (ac !== mine || !buf) return; // another sound started meanwhile
      const s = ac.createBufferSource();
      s.buffer = buf; s.loop = true; s.loopStart = 0; s.loopEnd = buf.loopEnd;
      s.connect(talk);
      s.start(0, rnd(0, buf.loopEnd));
      talk.gain.setTargetAtTime(0.32, ac.currentTime, 0.8);
    });
    // a spoon tapping a cup: 1 to 4 quick clinks
    const clink = (t) => {
      const n = Math.random() < 0.5 ? 1 : Math.floor(rnd(2, 5)), f = rnd(2600, 3800), gap = rnd(0.12, 0.2);
      for (let i = 0; i < n; i++) {
        const node = gain(1);
        send(node, 0.7);
        ring(t + i * gap + rnd(0, 0.02), f * rnd(0.98, 1.02), [[1, 1, rnd(0.18, 0.3)], [2.32, 0.5, 0.15], [4.25, 0.3, 0.1], [6.8, 0.15, 0.06]], rnd(0.025, 0.05), node);
      }
    };
    // the counter's bell: bright, ringing for a couple of seconds, a slight beat between two close tones
    const bell = (t) => {
      const node = gain(1);
      send(node, 0.6);
      const f = rnd(1900, 2300);
      ring(t, f, [[1, 1, 2.4], [1.006, 0.6, 2.2], [2.76, 0.35, 1.2], [5.4, 0.2, 0.6], [8.9, 0.08, 0.3]], 0.05, node);
    };
    return [
      every(1 / 7, clink),   // a spoon on a cup every ~7 s
      every(1 / 45, bell),   // the bell every ~45 s
    ];
  }
  function fire(out) {
    const roar = gain(0.5);
    bed('brown', out, bq('lowpass', 300), roar);
    bed('pink', out, bq('highpass', 3200), gain(0.025));
    return [
      every(1, (t) => roar.gain.setTargetAtTime(rnd(0.35, 0.65), t, 0.6)),
      every(9, (t) => {                                  // crackles, often in little clusters
        const n = Math.random() < 0.3 ? Math.floor(rnd(2, 6)) : 1;
        for (let i = 0; i < n; i++) burst(t + i * rnd(0.01, 0.05), rnd(0.002, 0.008), 'highpass', rnd(1500, 4500), 0.8, rnd(0.08, 0.45), out);
      }),
      every(0.5, (t) => burst(t, rnd(0.02, 0.04), 'bandpass', rnd(500, 1200), 1.5, rnd(0.25, 0.5), out)), // a pop
    ];
  }

  function play(id) {
    stopSound();
    ac = new AudioContext();
    const comp = ac.createDynamicsCompressor();
    master = gain(0);
    chain(master, comp, ac.destination);
    master.gain.setTargetAtTime(FULL * volume, ac.currentTime, 0.6); // fades in, at the volume chosen
    let events;
    if (id === 'rain') events = rain(master);
    else if (id === 'thunder') events = [...rain(master, 1.1), every(1 / 28, (t) => thunderClap(t, master))];
    else if (id === 'waves') events = waves(master);
    else if (id === 'cafe') events = cafe(master);
    else events = fire(master);
    startScheduler(events);
  }
  function stopSound() {
    clearInterval(sched); sched = null;
    if (ac) { const a = ac; ac = null; master = null; Object.keys(bufs).forEach((k) => delete bufs[k]); a.close().catch(() => {}); }
  }

  // ---------------------------------------------------------------- what plays: the sound, the timer
  // { id, endAt (ms, while playing with a timer), left (ms, while paused with a timer), paused }
  let now = null;
  const timeLeft = () => (!now ? 0 : now.paused ? now.left || 0 : now.endAt ? Math.max(0, now.endAt - Date.now()) : 0);
  const hasTimer = () => !!(now && (now.endAt || now.left));
  function start(id, secs) {
    play(id);
    now = { id, paused: false, endAt: secs ? Date.now() + secs * 1000 : null, left: null };
    render();
  }
  function togglePause() {
    if (!now) return;
    if (now.paused) {
      now.paused = false;
      if (now.left) { now.endAt = Date.now() + now.left; now.left = null; }
      if (ac) ac.resume();
    } else {
      now.paused = true;
      if (now.endAt) { now.left = Math.max(0, now.endAt - Date.now()); now.endAt = null; }
      if (ac) ac.suspend();
    }
    render();
  }
  function stop() {
    stopSound();
    now = null;
    if ($('ambVol')) $('ambVol').hidden = true;
    render();
  }
  window.ambientNow = () => (now ? { name: SOUNDS[now.id], paused: now.paused } : null); // full-menu.js
  window.stopAmbient = stop;

  // ---------------------------------------------------------------- the mini player beside the notch
  const mini = $('ambientMini');
  const PLAY = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M8 5.5v13l10.5-6.5z"/></svg>';
  const PAUSE = '<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="6.5" y="5" width="4" height="14" rx="1.2"/><rect x="13.5" y="5" width="4" height="14" rx="1.2"/></svg>';
  const fmt = (ms) => {
    const s = Math.ceil(ms / 1000), h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), r = s % 60;
    const p = (n) => String(n).padStart(2, '0');
    return h ? `${h}:${p(m)}:${p(r)}` : `${m}:${p(r)}`;
  };
  function placeMini() {
    if (mini.hidden) return;
    const r = island.getBoundingClientRect();
    let rightEdge = r.right;
    if (document.body.classList.contains('clock-mode') && island.classList.contains('collapsed')) {
      ['.notch-mic', '.notch-eq', '.notch-timer'].forEach((sel) => {
        const el = island.querySelector(sel);
        if (!el || parseFloat(getComputedStyle(el).opacity) < 0.05) return;
        rightEdge = Math.max(rightEdge, el.getBoundingClientRect().right);
      });
    }
    const themed = document.body.classList.contains('themed-notch') && !document.body.classList.contains('clock-mode');
    // measured where it really is (its containing box may not start at the window's left), then moved
    const want = rightEdge + (themed ? 0 : 8);
    const cur = parseFloat(mini.style.left) || 0;
    const got = mini.getBoundingClientRect().left;
    if (Math.abs(want - got) > 0.5) mini.style.left = `${Math.round(cur + want - got)}px`;
    // the light around it: the notch's own colour of the moment (Claude working, a message...)
    const glow = getComputedStyle(island).getPropertyValue('--glow');
    if (glow && mini.style.getPropertyValue('--glow') !== glow) mini.style.setProperty('--glow', glow);
  }
  function render() {
    mini.hidden = !now;
    document.body.classList.toggle('ambient-on', !!now);
    if (now) {
      $('ambPlay').innerHTML = now.paused ? PLAY : PAUSE;
      $('ambPlay').title = now.paused ? 'Tocar' : 'Pausar';
      $('ambName').textContent = SOUNDS[now.id];
      $('ambTime').hidden = !hasTimer();
      $('ambTime').textContent = fmt(timeLeft());
      mini.classList.toggle('paused', now.paused);
      placeMini();
    }
    renderScreen();
  }
  $('ambPlay').addEventListener('click', (e) => { e.stopPropagation(); togglePause(); });
  $('ambClose').addEventListener('click', (e) => { e.stopPropagation(); stop(); });
  // the volume: the icon opens / closes the bar under the player; it closes by itself 4 s after the last change
  let volTimer = null;
  const showVol = (on) => {
    $('ambVol').hidden = !on;
    $('ambVolBtn').setAttribute('aria-expanded', String(on));
    clearTimeout(volTimer);
    if (on) volTimer = setTimeout(() => showVol(false), 4000);
  };
  $('ambVolBtn').addEventListener('click', (e) => { e.stopPropagation(); showVol($('ambVol').hidden); });
  $('ambVolRange').addEventListener('input', (e) => {
    setVolume(Number(e.target.value) / 100);
    $('ambVolPct').textContent = `${e.target.value}%`;
    showVol(true); // keeps it open while it is being moved
  });
  $('ambVol').addEventListener('wheel', (e) => { // the wheel over it: 5% a step
    e.preventDefault();
    const r = $('ambVolRange');
    r.value = String(Math.min(100, Math.max(0, Number(r.value) + (e.deltaY < 0 ? 5 : -5))));
    r.dispatchEvent(new Event('input'));
  }, { passive: false });
  mini.addEventListener('pointerdown', (e) => e.stopPropagation()); // not a drag of Hawk
  if (window.ResizeObserver) new ResizeObserver(placeMini).observe(island);
  window.addEventListener('resize', placeMini);
  if (window.MutationObserver) {
    new MutationObserver(placeMini).observe(island, { attributes: true, attributeFilter: ['class'] });
    new MutationObserver(placeMini).observe(document.body, { attributes: true, attributeFilter: ['class', 'data-edge'] });
  }
  setInterval(() => {
    if (!now) return;
    if (hasTimer() && !now.paused && timeLeft() <= 0) { stop(); return; } // time is up: the sound and the player go
    if (hasTimer()) $('ambTime').textContent = fmt(timeLeft());
    placeMini();
  }, 250);

  // ---------------------------------------------------------------- the screen
  let step = 'pick';
  let chosen = null;
  let backTo = 'home';
  const TITLE = 'Escolha qual som ambiente você quer ouvir em segundo plano enquanto usa o computador:';
  const wheels = setupTimeWheels([...document.querySelectorAll('.snd .wheel')], (t) => { $('sndStart').disabled = t === 0; });

  $('sndCards').innerHTML = Object.entries(SOUNDS).map(([id, name]) =>
    `<button class="snd-card" data-snd="${id}">${svg(id)}<b>${name}</b><small></small></button>`).join('');
  function renderScreen() {
    document.querySelectorAll('.snd-step').forEach((s) => { s.hidden = s.dataset.step !== step; });
    $('sndTitle').textContent = step === 'pick' ? TITLE
      : step === 'mode' ? `${SOUNDS[chosen]}: como você quer ouvir?` : `${SOUNDS[chosen]}: por quanto tempo?`;
    document.querySelectorAll('.snd-card').forEach((c) => {
      const on = now && now.id === c.dataset.snd;
      c.classList.toggle('on', !!on);
      c.querySelector('small').textContent = on ? (now.paused ? 'Pausado' : hasTimer() ? `Tocando · ${fmt(timeLeft())}` : 'Tocando') : '';
    });
    $('sndStop').hidden = !now || step !== 'pick';
  }
  function goStep(s) { step = s; renderScreen(); }
  window.openSoundsView = () => {
    if (view !== 'sounds') backTo = view;
    step = 'pick';
    pinned = true;
    setView('sounds');
    if (!expanded) setExpanded(true);
    renderScreen();
  };
  const back = () => {
    if (step === 'timer') goStep('mode');
    else if (step === 'mode') goStep('pick');
    else setView(backTo || 'home');
  };
  $('sndBack').addEventListener('click', back);
  $('sndCards').addEventListener('click', (e) => {
    const c = e.target.closest('.snd-card');
    if (!c) return;
    chosen = c.dataset.snd;
    goStep('mode');
  });
  $('sndTimer').addEventListener('click', () => { goStep('timer'); api.focus(true); });
  $('sndLoop').addEventListener('click', () => { start(chosen, 0); setExpanded(false); });
  $('sndStart').addEventListener('click', () => { if (wheels.total() > 0) { start(chosen, wheels.total()); setExpanded(false); } });
  $('sndStop').addEventListener('click', stop);
  document.addEventListener('keydown', (e) => {
    if (!expanded || view !== 'sounds') return;
    if (e.key === 'Escape') { e.preventDefault(); e.stopImmediatePropagation(); back(); }
    else if (e.key === 'Enter' && step === 'timer' && !(e.target.closest && e.target.closest('button'))) { e.preventDefault(); $('sndStart').click(); }
  }, true);
  render();
})();
