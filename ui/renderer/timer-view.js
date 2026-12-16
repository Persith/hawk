/* Hawk panel (src/renderer): the Temporizador screen, inside the panel (P, the tab, its card, Ctrl+Alt+P).
   Pick hours / minutes / seconds: the mouse wheel over a number, or a click on it and W / S (or the arrows), as the
   tips on the left say. Iniciar (Enter) starts it and closes the panel: the countdown shows on the
   notch (countdown.js, which also gives timerEnd). Cancelar closes the panel. The time lives in
   src-tauri/src/timer.rs, so it keeps running with the panel closed. */

// three wheels (hours, minutes, seconds) set the time; shared with the Sons Ambientes' own timer (ambient.js).
// Returns total() in seconds; onChange(total) after every change.
function setupTimeWheels(wheels, onChange) {
  const pad = (n) => String(n).padStart(2, '0');
  const val = (w) => Number(w.dataset.value);
  const max = (w) => Number(w.dataset.max);
  const total = () => val(wheels[0]) * 3600 + val(wheels[1]) * 60 + val(wheels[2]);

  function render(w) {
    const v = val(w);
    const m = max(w) + 1;
    const stack = document.createElement('div');
    stack.className = 'stack';
    // the number before and after the chosen one (and one more each side, hidden by the fade)
    for (let d = -2; d <= 2; d += 1) {
      const i = document.createElement('i');
      i.textContent = pad((v + d + m) % m);
      if (d === 0) i.className = 'now';
      stack.append(i);
    }
    w.replaceChildren(stack);
    w.setAttribute('aria-valuenow', String(v));
    if (onChange) onChange(total());
  }
  function step(w, n) {
    const m = max(w) + 1;
    w.dataset.value = String(((val(w) + n) % m + m) % m);
    render(w);
  }
  // two ways to change a number, nothing else (no dragging):
  //   the mouse over it and the wheel: up goes up, down goes down
  //   a click on it (it lights up), then W or ↑ to go up, S or ↓ to go down
  const UP = { w: 1, arrowup: 1 };
  const DOWN = { s: 1, arrowdown: 1 };
  wheels.forEach((w) => {
    render(w);
    w.addEventListener('pointerdown', () => { api.focus(true); w.focus(); }); // the keys come to the panel
    w.addEventListener('wheel', (e) => { e.preventDefault(); step(w, e.deltaY < 0 ? 1 : -1); }, { passive: false });
    w.addEventListener('keydown', (e) => {
      if (e.ctrlKey || e.altKey || e.metaKey) return;
      const k = e.key.toLowerCase();
      if (!UP[k] && !DOWN[k]) return;
      e.preventDefault();
      e.stopPropagation(); // S is also the panel's play / pause (core.js): here it only changes the number
      step(w, UP[k] ? 1 : -1);
    });
  });
  return { total };
}

(() => {
  const wheels = [...document.querySelectorAll('.tm .wheel')];
  const { total } = setupTimeWheels(wheels, (t) => { $('tmStart').disabled = t === 0; });

  function start() {
    if (total() <= 0) return;
    api.timerStart(total());
    setExpanded(false);
  }
  $('tmStart').addEventListener('click', start);
  $('tmCancel').addEventListener('click', () => setExpanded(false));
  $('tmStop').addEventListener('click', () => api.timerStop());
  document.addEventListener('keydown', (e) => {
    if (!expanded || view !== 'timer' || e.key !== 'Enter' || e.ctrlKey || e.altKey) return;
    if (e.target.closest && e.target.closest('input, textarea, button')) return; // a focused button clicks itself
    e.preventDefault();
    start();
  });

  // a countdown already running: how much is left (Iniciar replaces it, Parar ends it)
  setInterval(() => {
    if (!expanded || view !== 'timer') return;
    const left = typeof timerEnd === 'number' ? Math.max(0, timerEnd - Date.now()) : 0;
    $('tmRunning').hidden = !left;
    if (left) $('tmLeft').textContent = fmtLeft(left);
  }, 250);

  // the screen opened: the keyboard comes to the panel (Enter, Esc); no number is chosen until you click one
  window.openTimerView = () => {
    pinned = true;
    setView('timer');
    if (!expanded) setExpanded(true);
    api.focus(true);
    if (wheels.includes(document.activeElement)) document.activeElement.blur();
  };
  // the P tab: the keyboard too (quick-tabs.js calls openTimerView() directly)
  const timerTab = document.querySelector('.tab[data-goto="timer"]');
  if (timerTab) timerTab.addEventListener('click', () => openTimerView());
  // Ctrl+Alt+P (src-tauri/src/shortcuts.rs): this screen; again while it is open, the panel closes
  api.onTimerShow(() => { if (expanded && view === 'timer') setExpanded(false); else openTimerView(); });
})();
