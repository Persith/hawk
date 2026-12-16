/* Hawk panel (src/renderer): the Temporizador (Ctrl+Alt+P, src-tauri/src/timer.rs) on the closed notch.
   Running: the notch grows to the right and the countdown shows there, in blue.
   Finished: yellow eyes and "Temporizador finalizado!" under the notch, until you open Hawk (shortcut or mouse). */
let timerEnd = null;
let timerTick = null;

function fmtLeft(ms) {
  const t = Math.ceil(ms / 1000);
  const h = Math.floor(t / 3600);
  const m = Math.floor(t / 60) % 60;
  const s = String(t % 60).padStart(2, '0');
  return h ? `${h}:${String(m).padStart(2, '0')}:${s}` : `${m}:${s}`;
}
function tickTimer() {
  if (!timerEnd) { clearInterval(timerTick); timerTick = null; return; }
  const left = Math.max(0, timerEnd - Date.now());
  $('notchTimer').textContent = fmtLeft(left);
  island.classList.toggle('timer-long', left >= 3600 * 1000); // h:mm:ss needs a little more room
}

api.onTimer(({ end, done }) => {
  timerEnd = end || null;
  island.classList.toggle('timer-on', !!timerEnd);
  if (timerEnd) { tickTimer(); if (!timerTick) timerTick = setInterval(tickTimer, 250); } else tickTimer();
  // finished while you are looking at the open panel: that counts as seen
  if (done && expanded) { api.timerSeen(); return; }
  island.classList.toggle('timer-done', !!done);
});

// opening Hawk (shortcut or mouse) is seeing it: the yellow eyes and the message go away (core.js setExpanded)
function timerOpened() {
  if (!island.classList.contains('timer-done')) return;
  island.classList.remove('timer-done');
  api.timerSeen();
}
