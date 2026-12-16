/* Hawk panel (src/renderer): Lembrete de Água (src-tauri/src/water.rs keeps the time and what was chosen).
   The screen (full menu card "Lembrete de Água", or Buscar + Enter): how often (30 min, 1 h, 2 h), and, once one
   is on, Pausar por hoje / Desativar lembretes. The back arrow and Esc return to where you came from.
   Time to drink: the closed notch grows a little and fills with blue water, "Hora de beber água!", with
   Bebi água (the next one counts from now) and Cancelar por hoje. It never takes the keyboard from the app you
   are typing in. With the panel open (a menu, a tool), it waits until the panel closes, so nothing is
   interrupted; meanwhile a small drop in the top bar says one is waiting. */
(() => {
  let water = { every: 0, next: 0, paused: false, due: false };
  let backTo = 'home';
  const LABEL = { 1800: '30 minutos', 3600: '1 hora', 7200: '2 horas' };
  const hhmm = (ms) => new Date(ms).toLocaleTimeString('pt-BR', { hour: '2-digit', minute: '2-digit' });

  // the line under the question, and the full menu card's description
  window.waterSummary = () => {
    if (!water.every) return 'Desativado';
    const each = `A cada ${LABEL[water.every] || `${Math.round(water.every / 60)} minutos`}`;
    if (water.paused) return `${each} · pausado hoje, volta amanhã`;
    if (water.due) return `${each} · hora de beber água`;
    return `${each} · próximo às ${hhmm(water.next)}`;
  };

  function renderScreen() {
    $('waterStatus').textContent = waterSummary();
    // Ajustes > Lembrete de Água: the same line under "Intervalo dos lembretes"
    if ($('setWaterSub')) $('setWaterSub').textContent = waterSummary();
    $('waterStatus').classList.toggle('on', !!water.every && !water.paused);
    document.querySelectorAll('.wt-opt').forEach((b) => b.classList.toggle('on', Number(b.dataset.every) === water.every));
    $('waterCancel').hidden = !water.every;
    $('waterPause').disabled = water.paused;
    $('waterPause').textContent = water.paused ? 'Pausado por hoje' : 'Pausar por hoje';
  }

  // time to drink: only on the closed notch; with the panel open it waits (a drop in the top bar says so)
  function renderReminder() {
    const show = water.due && !expanded;
    if (show && !island.classList.contains('water-due')) {
      island.classList.remove('peeking', 'peek-volume', 'bt-peeking');
      island.classList.add('water-due');
      // the water rises from the bottom (restarted each time it shows)
      const fill = island.querySelector('.water-fill');
      fill.style.animation = 'none';
      void fill.offsetWidth;
      fill.style.animation = '';
    } else if (!show && island.classList.contains('water-due')) island.classList.remove('water-due');
    // (only real changes: this runs from a watch on the island's classes, and any write to them, even one that
    // changes nothing, would call it again)
    const waiting = water.due && expanded;
    if (document.body.classList.contains('water-waiting') !== waiting) document.body.classList.toggle('water-waiting', waiting);
  }

  api.onWater((w) => {
    water = w || water;
    renderScreen();
    renderReminder();
    if (typeof refreshFullMenu === 'function') refreshFullMenu();
  });
  api.waterState().then((w) => { if (w) { water = w; renderScreen(); renderReminder(); } }).catch(() => {});
  // the panel closed: a reminder that came meanwhile shows now (and opening hides it until then)
  new MutationObserver(() => renderReminder()).observe(island, { attributes: true, attributeFilter: ['class'] });

  // ---- the reminder's buttons (no keyboard focus taken: they are plain clicks on the notch)
  const close = () => { island.classList.remove('water-due'); };
  $('waterDrank').addEventListener('click', (e) => { e.stopPropagation(); close(); api.waterDrank(); });
  $('waterToday').addEventListener('click', (e) => { e.stopPropagation(); close(); api.waterPause(); });
  $('water').addEventListener('pointerdown', (e) => e.stopPropagation()); // not a drag, not the notch's click

  // ---- the screen
  window.openWaterView = () => {
    if (view !== 'water') backTo = view;
    pinned = true;
    setView('water');
    if (!expanded) setExpanded(true);
    renderScreen();
  };
  const goBack = () => setView(backTo || 'home');
  $('waterBack').addEventListener('click', goBack);
  document.addEventListener('keydown', (e) => {
    if (e.key !== 'Escape' || !expanded || view !== 'water') return;
    e.preventDefault();
    e.stopImmediatePropagation(); // Esc goes back, it does not close the panel
    goBack();
  }, true);
  document.querySelectorAll('.wt-opt').forEach((b) => b.addEventListener('click', () => api.waterSet(Number(b.dataset.every))));
  $('waterPause').addEventListener('click', () => api.waterPause());
  $('waterOff').addEventListener('click', () => api.waterOff());
  // the "próximo às" line stays right while the screen is open
  setInterval(() => { if (expanded && view === 'water') renderScreen(); }, 5000);
})();
