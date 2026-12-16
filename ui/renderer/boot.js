/* Hawk panel (src/renderer): Start-up: shared helpers, first render and the 1-second tick. Loaded last. */
// ---------------------------------------------------------------- helpers
function flash(id) {
  const el = $(id);
  el.classList.remove('flash');
  void el.offsetWidth;
  el.classList.add('flash');
}

// ---------------------------------------------------------------- boot
api.onClaude(onClaude);
api.onMedia(onMedia);
tickClock();
renderClaude();
renderMusic();
setInterval(() => {
  tickClock();
  renderTimeline();
  if (ag.aggregate() === 'working') renderAg(); // also refreshes the detail timer when Antigravity is shown
  if (aggregateState() === 'working') {
    const s = focusSession();
    if (view === 'claude') $('cdTimer').textContent = fmt(elapsed(s));
    $('claudeBig').textContent = fmt(elapsed(s));
  }
}, 1000);


setView('home');
