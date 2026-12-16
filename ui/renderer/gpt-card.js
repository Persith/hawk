/* Hawk panel (src/renderer): GPT Codex card (Ajustes > GPT Codex). Two sources, one state machine:
   - OpenAI Codex (CLI / desktop app) through its hooks (src-tauri/src/codex.rs): the same events as Claude Code,
     so the card shows the steps, holds permission requests for Permitir / Negar, and the finished answer opens
     the reply window, where the next task goes back to the same session (codex exec resume).
   - the ChatGPT app for Windows, watched by its window (chatgpt.rs): only "writing" / "done".
   A click on the card opens the agent detail screen (view 'codex', shared with Claude / Antigravity). */
const gpt = createClaudeState(Date.now, 'hawk.jobs.gpt');
const gptOn = () => !document.body.classList.contains('svc-off-chatgpt');

const GPT_ICON = '<img src="icons/chatgpt.svg" alt="" style="width:18px;height:18px">';
function gptRow(title, sub) {
  const row = document.createElement('div');
  row.className = 'bt-row';
  const icon = document.createElement('span');
  icon.className = 'bt-icon';
  icon.innerHTML = GPT_ICON;
  row.append(icon, textBlock(title, sub));
  return row;
}

function renderGpt() {
  if (!$('gptTile')) return;
  let st = 'idle';
  let s = null;
  try { st = gpt.aggregate(); s = gpt.focus(); } catch { return; }
  $('gptTile').dataset.state = st;
  let big = String(gpt.jobsToday);
  let sub = gpt.jobsToday === 1 ? 'tarefa hoje' : 'tarefas hoje';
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
  $('gptBig').textContent = big;
  $('gptSub').textContent = sub;
  if (typeof renderTileDetail === 'function') renderTileDetail('gpt', s, st);
  if (typeof renderHome === 'function') renderHome();
  renderEyes();
  if (view === 'codex') renderDetail();
}

// the ChatGPT app (no hooks): bring it to the front
async function openGpt() {
  setExpanded(false);
  const ok = await api.gptOpen().catch(() => false);
  if (!ok) setTimeout(() => showBt([gptRow('O app ChatGPT não está aberto', 'Abra o ChatGPT para o Hawk acompanhar as respostas')], { ms: 3000 }), 450);
}

api.onChatgpt((evt) => {
  if (!gptOn() || !gpt.handle(evt)) return;
  if (evt.hook_event_name === 'Stop' && expanded && view === 'codex') { markSeen(); return; }
  flash('gptTile');
  renderGpt();
  // a Codex permission request held by Hawk: open straight on the buttons
  if (evt.hawk_request_id) {
    if (!expanded) autoOpened = true;
    setView('codex');
    setExpanded(true);
    return;
  }
  if (evt.hook_event_name === 'Stop' && !expanded) {
    const s = gpt.focus();
    const who = evt.source === 'codex' ? 'Codex terminou a tarefa' : 'ChatGPT terminou a resposta';
    showBt([gptRow(who, s && s.started ? `em ${fmt(elapsed(s))} · clique no card para ver` : 'clique no card para ver')], { ms: 5000 });
  }
});
setInterval(() => { if (gptOn() && gpt.aggregate() === 'working') renderGpt(); }, 1000);

// ---- Ajustes > GPT Codex: the command for the trust step (/hooks) and "Testar conexão"
(function codexHelp() {
  const cmd = $('codexCmd');
  if (!cmd) return;
  api.codexCli().then((c) => { if (c) cmd.textContent = c; }).catch(() => {});
  $('codexCmdCopy').addEventListener('click', () => {
    if (navigator.clipboard) navigator.clipboard.writeText(cmd.textContent).then(() => {
      $('codexCmdCopy').textContent = 'Copiado';
      setTimeout(() => { $('codexCmdCopy').textContent = 'Copiar'; }, 1500);
    }, () => {});
  });
  const btn = $('codexTestBtn');
  const msg = $('codexTestMsg');
  btn.addEventListener('click', async () => {
    btn.disabled = true;
    msg.className = 'codex-test-msg';
    msg.textContent = 'Testando… (até 40 s)';
    let r = null;
    try { r = await api.codexTest(); } catch { r = null; }
    btn.disabled = false;
    if (r && r.ok) { msg.className = 'codex-test-msg ok'; msg.textContent = 'Funcionando ✓ O Codex está chamando o Hawk.'; }
    else { msg.className = 'codex-test-msg error'; msg.textContent = (r && r.error) || 'Não deu para testar agora.'; }
  });
})();
