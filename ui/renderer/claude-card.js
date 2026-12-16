/* Hawk panel (src/renderer): Clock, the Claude Code card and the agent detail screen (also used by Antigravity), the eyes. */
// ---------------------------------------------------------------- clock
const DAYS = ['Domingo', 'Segunda', 'Terça', 'Quarta', 'Quinta', 'Sexta', 'Sábado'];
const MONTHS = ['Janeiro', 'Fevereiro', 'Março', 'Abril', 'Maio', 'Junho', 'Julho', 'Agosto', 'Setembro', 'Outubro', 'Novembro', 'Dezembro'];
const pad = (n) => String(n).padStart(2, '0');
function tickClock() {
  const d = new Date();
  $('date').textContent = `${DAYS[d.getDay()]} ${d.getDate()} de ${MONTHS[d.getMonth()]} ${d.getFullYear()}`;
  const hm = `${pad(d.getHours())}:${pad(d.getMinutes())}`;
  $('clock').textContent = hm;
  document.querySelectorAll('.notch-clock').forEach((el) => { if (el.textContent !== hm) el.textContent = hm; });
}

// ---------------------------------------------------------------- claude
const VERB = { read: 'Lendo', edit: 'Editando', run: 'Executando' };
const PHASES = ['read', 'edit', 'run', 'done'];
const claude = createClaudeState(Date.now, 'hawk.jobs.claude');
const seenTimers = {};

function onClaude(evt) {
  if (!claude.handle(evt)) return;
  if (evt.hook_event_name === 'Stop' && expanded && view === 'claude') { markSeen(); return; }
  flash('claudeTile');
  renderClaude();
  // A permission request / question held by Hawk: open straight on the buttons, without taking keyboard focus.
  if (evt.hawk_request_id || evt.hawk_question_id) {
    if (!expanded) autoOpened = true;
    setView('claude');
    setExpanded(true);
  }
}

// the detail screen shows Claude, Antigravity or GPT Codex, depending on the card that opened it
const detailSrc = () => (view === 'antigravity' ? ag : view === 'codex' ? gpt : claude);

api.onPermissionClosed(({ id, decision }) => {
  const isGpt = gpt.closePermission(id, decision);
  if (!isGpt && !claude.closePermission(id, decision)) return;
  if (isGpt) renderGpt(); else renderClaude();
  // nothing else waiting: fold back the panel we opened ourselves
  if (autoOpened && !hovering && claude.aggregate() !== 'attention' && gpt.aggregate() !== 'attention') { autoOpened = false; setExpanded(false); }
});

document.querySelectorAll('[data-permission]').forEach((b) =>
  b.addEventListener('click', () => {
    const id = Number($('cdActions').dataset.id);
    if (id) api.permission(id, b.dataset.permission);
  }));

// ---- AskUserQuestion: one question at a time; multi-select questions need "Enviar"
// draft = { id, step, answers: { question: label }, picked: Set } for the question on screen
let draft = null;
function questionDraft(q) {
  if (!draft || draft.id !== q.id) draft = { id: q.id, step: 0, answers: {}, picked: new Set() };
  return draft;
}
function nextQuestion(q, answer) {
  const d = questionDraft(q);
  d.answers[q.questions[d.step].question] = answer;
  d.picked = new Set();
  if (d.step + 1 < q.questions.length) { d.step += 1; renderDetail(); return; }
  api.answerQuestion(q.id, d.answers);
}
$('cdOptions').addEventListener('click', (e) => {
  const b = e.target.closest('[data-option]');
  const s = detailSrc().focus();
  if (!b || !s || !s.question) return;
  const q = s.question;
  const d = questionDraft(q);
  const cur = q.questions[d.step];
  if (!cur.multiSelect) { nextQuestion(q, b.dataset.option); return; }
  if (d.picked.has(b.dataset.option)) d.picked.delete(b.dataset.option); else d.picked.add(b.dataset.option);
  renderDetail();
});
$('cdQOk').addEventListener('click', () => {
  const s = claude.focus();
  if (!s || !s.question || !draft || !draft.picked.size) return;
  nextQuestion(s.question, [...draft.picked].join(', '));
});
$('cdQTerminal').addEventListener('click', () => {
  const s = claude.focus();
  if (s && s.question) api.permission(s.question.id, 'terminal');
});

// ---- Reply window for a finished session
const replyReady = new Set(); // sessions whose wake hook is waiting for a reply
api.onReplyReady(({ session_id: sid, ready }) => {
  if (ready) replyReady.add(sid); else replyReady.delete(sid);
  if (isDetail(view)) renderDetail();
});
$('cdReplyBtn').addEventListener('click', () => {
  if (view === 'antigravity') {
    // Antigravity: the same window, read only (Hawk can't send it the next task)
    const s = ag.focus();
    if (s && s.message) api.openReplyView({ id: s.id, project: s.project || 'Antigravity', prompt: s.prompt || '', message: s.message });
    return;
  }
  const s = detailSrc().focus();
  if (s) api.openReply(s.id);
});

// Session list: pick which session the detail screen shows.
$('cdSessions').addEventListener('click', (e) => {
  const b = e.target.closest('[data-session]');
  if (!b) return;
  detailSrc().select(b.dataset.session);
  renderDetail();
});

// "Done stays blue until you look. Then it turns green and slowly fades away."
// Looking = the detail screen of that source is open.
function markSeen(which) {
  const key = which || (view === 'antigravity' ? 'ag' : view === 'codex' ? 'gpt' : 'claude');
  const src = key === 'ag' ? ag : key === 'gpt' ? gpt : claude;
  if (!src.markSeen()) return;
  renderClaude();
  renderAg();
  renderGpt();
  clearTimeout(seenTimers[key]);
  seenTimers[key] = setTimeout(() => { src.clearSeen(); renderClaude(); renderAg(); renderGpt(); }, 7000);
}
const aggregateState = () => claude.aggregate();
const focusSession = () => claude.focus();
// The notch's eyes: Claude, Antigravity and ChatGPT together (when their cards are on); whichever needs you most wins.
const EYE_ORDER = ['attention', 'working', 'done', 'seen', 'idle'];
const agOn = () => !document.body.classList.contains('no-ag') && !document.body.classList.contains('svc-off-antigravity');
const claudeOn = () => !document.body.classList.contains('no-claude') && !document.body.classList.contains('svc-off-claude');
function eyeState() {
  const a = claudeOn() ? claude.aggregate() : 'idle';
  let b = 'idle';
  try { if (agOn()) b = ag.aggregate(); } catch { /* Antigravity state not set up yet (start-up) */ }
  let c = 'idle';
  try { if (gptOn() && !document.body.classList.contains('svc-off-chatgpt')) c = gpt.aggregate(); } catch { /* ChatGPT state not set up yet (start-up, gpt-card.js) */ }
  return [a, b, c].sort((x, y) => EYE_ORDER.indexOf(x) - EYE_ORDER.indexOf(y))[0];
}
function renderEyes() { island.dataset.claude = eyeState(); }

const fmt = (ms) => {
  const sec = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(sec / 3600);
  const m = Math.floor((sec % 3600) / 60);
  return h ? `${h}:${pad(m)}:${pad(sec % 60)}` : `${m}:${pad(sec % 60)}`;
};
const elapsed = (s) => (s && s.started ? (s.finished || Date.now()) - s.started : 0);
const firstLine = (t, n = 60) => {
  const line = String(t || '').split('\n').find((l) => l.trim()) || '';
  return line.length > n ? `${line.slice(0, n - 1)}…` : line;
};
const baseName = (p) => String(p || '').split(/[\\/]/).filter(Boolean).pop() || '';

function renderClaude() {
  const st = aggregateState();
  renderEyes();
  const s = focusSession();
  // Claude's own state (island.dataset.claude mixes in Antigravity for the eyes)
  $('claudeTile').dataset.state = st;
  island.dataset.cc = st;

  // tile
  let big = String(claude.jobsToday);
  let sub = claude.jobsToday === 1 ? 'tarefa hoje' : 'tarefas hoje';
  if (st === 'working') {
    big = fmt(elapsed(s));
    sub = s.phase ? [VERB[s.phase] || 'Trabalhando', baseName(s.target)].filter(Boolean).join(' ') : 'Pensando';
  } else if (st === 'attention') {
    big = 'Sua vez';
    sub = s.permission ? `Permitir ${s.permission.tool}?` : firstLine(s.message, 40);
  } else if (st === 'done' || st === 'seen') {
    big = 'Pronto';
    sub = firstLine(s.prompt, 40) || `em ${fmt(elapsed(s))}`;
  }
  $('claudeBig').textContent = big;
  $('claudeSub').textContent = sub;
  renderTileDetail('claude', s, st);
  renderHome();
  if (view === 'claude') renderDetail();
}

function renderDetail() {
  const isAg = view === 'antigravity';
  const isGpt = view === 'codex';
  const src = detailSrc();
  const name = isAg ? 'Antigravity' : isGpt ? 'Codex' : 'Claude';
  const st = src.aggregate();
  const s = src.focus();
  island.dataset.detail = st;
  $('cdIcon').src = isAg ? 'icons/antigravity.png' : isGpt ? 'icons/chatgpt.svg' : 'icons/claude.svg';
  $('cdProject').textContent = s ? name : 'nenhuma sessão ainda'; // the app, never the session's folder name
  // waiting for you: the big number becomes "Sua vez" (the 1-second tick only rewrites it while working)
  $('cdTimer').textContent = st === 'attention' ? 'Sua vez' : fmt(elapsed(s));
  $('cdTimer').classList.toggle('word', st === 'attention');
  const step = s ? PHASES.indexOf(s.phase) + 1 : 0;
  const file = s ? baseName(s.target) : '';
  const status = {
    idle: s ? `Última tarefa levou ${fmt(elapsed(s))}` : `Aguardando o ${name}`,
    working: s && s.phase ? `${[VERB[s.phase], file].filter(Boolean).join(' ')} · etapa ${step} de 4` : 'Pensando…',
    attention: 'Esperando por você',
    done: `Pronto em ${fmt(elapsed(s))}`,
    seen: `Pronto em ${fmt(elapsed(s))}`,
  }[st];
  $('cdStatus').textContent = status;

  renderSessions(src, s);

  const body = $('cdBody');
  const chip = $('cdChip');
  const actions = $('cdActions');
  const perm = s && s.state === 'attention' ? s.permission : null;
  const quest = s && s.state === 'attention' ? s.question : null;
  actions.hidden = !perm;
  actions.dataset.id = perm ? perm.id : '';
  $('cdQuestion').hidden = !quest;
  $('cdCard').classList.toggle('asking', !!(perm || quest));
  // Claude finished: open the answer in its own window, with a box for the next task
  // (K opens it too)
  const finished = !!(s && !perm && !quest && s.finished && ['done', 'seen', 'idle'].includes(s.state)
    && (!isAg || (s.message && !document.body.classList.contains('no-ag-replies'))) // Ajustes > Antigravity > Ver resposta
    && (!isGpt || (!!s.message && !String(s.id).startsWith('gpt:')))); // the ChatGPT app: no answer text to show
  $('cdReply').hidden = !finished;
  // layout: finished -> timer on the left, the answer on the right; a question -> room for its options
  $('cdView').classList.toggle('finished', finished);
  $('cdView').classList.toggle('q', !!quest);
  if (finished) $('cdReplyBtn').title = isGpt || (!isAg && replyReady.has(s.id)) ?'Ver a resposta e mandar a próxima tarefa' : 'Ver a resposta';
  if (quest) {
    const d = questionDraft(quest);
    const q = quest.questions[d.step];
    chip.textContent = 'PERGUNTA';
    $('cdFile').textContent = q.header || 'Escolha uma opção';
    $('cdNote').textContent = quest.questions.length > 1 ? `${d.step + 1}/${quest.questions.length}` : '';
    body.className = 'cd-card-body question';
    body.textContent = q.question;
    $('cdOptions').replaceChildren(...(q.options || []).map((o) => {
      const b = document.createElement('button');
      b.className = `cd-opt${d.picked.has(o.label) ? ' on' : ''}`;
      b.dataset.option = o.label;
      b.textContent = o.label;
      if (o.description) b.title = o.description;
      return b;
    }));
    $('cdQOk').hidden = !q.multiSelect;
    $('cdQOk').disabled = !d.picked.size;
  } else if (perm) {
    chip.textContent = 'PERMISSÃO';
    $('cdFile').textContent = perm.tool || '';
    $('cdNote').textContent = '';
    body.className = 'cd-card-body code';
    body.textContent = firstLine(perm.what, 160) || `${name} quer usar ${perm.tool}`;
  } else if (s && (st === 'done' || st === 'seen' || st === 'attention') && s.message) {
    chip.textContent = st === 'attention' ? 'PEDIDO' : 'PRONTO';
    $('cdFile').textContent = st === 'attention' ? `${name} está esperando` : firstLine(s.prompt, 30);
    $('cdNote').textContent = '';
    body.className = 'cd-card-body';
    body.textContent = s.message;
  } else if (s && s.tool) {
    chip.textContent = s.tool.slice(0, 5).toUpperCase();
    $('cdFile').textContent = baseName(s.target) || s.tool;
    $('cdNote').textContent = s.phase === 'edit' ? 'em edição' : s.phase === 'read' ? 'lendo' : '';
    body.className = 'cd-card-body code';
    body.textContent = firstLine(s.detail, 160) || '…';
  } else if (s && s.prompt) {
    chip.textContent = 'PEDIDO';
    $('cdFile').textContent = 'Seu pedido';
    $('cdNote').textContent = '';
    body.className = 'cd-card-body';
    body.textContent = s.prompt;
  } else {
    // nothing from this source yet: clear what the other source left on the shared screen
    chip.textContent = '—';
    $('cdFile').textContent = '';
    $('cdNote').textContent = '';
    body.className = 'cd-card-body';
    body.textContent = `Envie um pedido no ${name} e ele aparece aqui.`;
  }

  document.querySelectorAll('.phase').forEach((el) => {
    const p = el.dataset.phase;
    el.classList.toggle('lit', !!(s && s.phases.has(p)));
    el.classList.toggle('now', !!(s && st === 'working' && s.phase === p));
  });
  renderBarTitle();
}

// One pill per session (only when there is more than one): state dot + "Sessão N" (never the folder name).
function renderSessions(src, focused) {
  const box = $('cdSessions');
  const all = src.list();
  box.hidden = all.length < 2;
  if (box.hidden) { box.replaceChildren(); return; }
  box.replaceChildren(...all.map((s, i) => {
    const b = document.createElement('button');
    b.className = `sess${s === focused ? ' on' : ''}`;
    b.dataset.session = s.id;
    b.dataset.state = s.state;
    const dot = document.createElement('i');
    const label = document.createElement('span');
    label.textContent = `Sessão ${i + 1}`;
    b.append(dot, label);
    return b;
  }));
}

function renderBarTitle() {
  const el = $('barTitle');
  if (view === 'claude') el.innerHTML = 'Claude <em>Code</em>';
  else if (view === 'antigravity') el.textContent = 'Antigravity';
  else if (view === 'codex') el.textContent = 'GPT Codex';
  else if (view === 'music') el.textContent = 'Música';
  else if (view === 'settings') el.textContent = 'Ajustes';
  else if (view === 'size') el.textContent = 'Tamanho do Hawk';
  else if (view === 'colors') el.textContent = 'Cores do Hawk';
  else if (view === 'menucolors') el.textContent = 'Cores do menu';
  else if (view === 'eyes') el.textContent = 'Estilo dos olhos';
  else if (view === 'keys') el.textContent = 'Atalhos do teclado';
  else if (view === 'timer') el.textContent = 'Temporizador';
  else if (view === 'water') el.textContent = 'Lembrete de Água';
  else if (view === 'sounds') el.textContent = 'Sons Ambientes';
  else if (view === 'convert') el.textContent = 'Conversão de arquivos';
  else if (view === 'devkit') el.textContent = 'Kit Desenvolvedor';
  else if (view === 'notes') el.textContent = 'Nova nota';
  else if (view === 'quicktab-pick') el.textContent = typeof window.quickTabPickTitle === 'function' ? window.quickTabPickTitle() : 'Trocar atalho';
  else el.textContent = '';
}
