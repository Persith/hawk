/* Hawk panel (src/renderer): Antigravity card: same state machine as Claude, fed from its transcripts. */
// ---------------------------------------------------------------- antigravity
// Same state machine as Claude, fed by main from Antigravity's transcripts.
const ag = createClaudeState(Date.now, 'hawk.jobs.ag');
function renderAg() {
  const st = ag.aggregate();
  const s = ag.focus();
  $('agTile').dataset.state = st;
  let big = String(ag.jobsToday);
  let sub = ag.jobsToday === 1 ? 'tarefa hoje' : 'tarefas hoje';
  if (st === 'working') {
    big = fmt(elapsed(s));
    sub = s.phase ? [VERB[s.phase] || 'Trabalhando', baseName(s.target)].filter(Boolean).join(' ') : 'Pensando';
  } else if (st === 'attention') {
    big = 'Sua vez';
    sub = firstLine(s.message, 40);
  } else if (st === 'done' || st === 'seen') {
    big = 'Pronto';
    sub = firstLine(s.prompt, 40) || `em ${fmt(elapsed(s))}`;
  }
  $('agBig').textContent = big;
  $('agSub').textContent = sub;
  $('agTile').title = s && s.project ? s.project : '';
  renderTileDetail('ag', s, st);
  renderHome();
  renderEyes();
  if (view === 'antigravity') renderDetail();
}
api.onAntigravity((evt) => {
  if (!ag.handle(evt)) return;
  if (evt.hook_event_name === 'Stop' && expanded && view === 'antigravity') { markSeen(); return; }
  flash('agTile');
  renderAg();
});
