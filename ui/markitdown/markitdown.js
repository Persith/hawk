/* Conversor MarkItDown (the panel's O tab or its card, src-tauri/src/markitdown.rs): pick a file in Explorer (or paste a YouTube
   link), watch the conversion's percentage, then a popup: the .md's place with OK / Abrir pasta, or the error with
   Tentar novamente / Fechar. A file of a type MarkItDown does not read (after "Todos os arquivos") gets a popup and
   Explorer opens again. Closing (OK, Abrir pasta, Fechar, X, Esc) closes the window; the notch stays as it was. */
const $ = (id) => document.getElementById(id);
let lastSource = null; // for "Tentar novamente"

const ICONS = {
  ok: '<svg viewBox="0 0 24 24"><path d="M5 12.5l4.5 4.5L19 7.5"/></svg>',
  err: '<svg viewBox="0 0 24 24"><path d="M12 7v6M12 17h.01"/><circle cx="12" cy="12" r="9"/></svg>',
  warn: '<svg viewBox="0 0 24 24"><path d="M12 9v4M12 17h.01M10.3 3.9 2.4 18a2 2 0 0 0 1.7 3h15.8a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0z"/></svg>',
};

function popup({ kind, title, text, path, actions }) {
  $('dIcon').className = `icon ${kind}`;
  $('dIcon').innerHTML = ICONS[kind];
  $('dTitle').textContent = title;
  $('dText').textContent = text || '';
  $('dPath').hidden = !path;
  $('dPath').textContent = path || '';
  $('dPath').title = path || '';
  $('dActions').replaceChildren(...actions.map(([label, primary, fn]) => {
    const b = document.createElement('button');
    b.className = `btn${primary ? ' primary' : ''}`;
    b.textContent = label;
    b.addEventListener('click', () => { $('scrim').hidden = true; fn(); });
    return b;
  }));
  $('scrim').hidden = false;
  const first = $('dActions').querySelector('.primary') || $('dActions').firstChild;
  if (first) first.focus();
}

function show(view) {
  $('choose').hidden = view !== 'choose';
  $('working').hidden = view !== 'working';
}
// the stage only: the spinner keeps turning until md-done (there is no real percentage to show)
function setPct(_pct, what) { if (what) $('what').textContent = what; }
function note(text) { $('note').hidden = !text; $('note').textContent = text || ''; fit(); }

async function start(src, label) {
  lastSource = { src, label };
  note('');
  const r = await md.convert(src);
  if (r && r.unsupported) { unsupported(label); return; }
  if (!r || !r.ok) { failed((r && r.error) || 'Não deu para começar a conversão.'); return; }
  $('file').textContent = label;
  setPct(0, 'Começando');
  show('working');
}

function unsupported(name) {
  popup({
    kind: 'warn', title: 'Tipo de arquivo não suportado',
    text: `${name ? `"${name}" não` : 'Esse arquivo não'} é de um tipo que o MarkItDown converte. O Explorer abre de novo para você escolher outro (ou fechar).`,
    actions: [['OK', true, pickFile]], // back to Explorer, with the supported types filter
  });
}
function failed(error) {
  show('choose');
  popup({
    kind: 'err', title: 'Não deu para converter', text: error,
    actions: [['Fechar', false, () => md.close()], ['Tentar novamente', true, () => lastSource && start(lastSource.src, lastSource.label)]],
  });
}

async function pickFile() {
  const r = await md.pick();
  if (!r) return; // cancelled
  if (r.unsupported !== undefined) { unsupported(r.unsupported); return; } // popup, then Explorer again ("Escolher outro")
  const name = r.path.split(/[\\/]/).pop();
  start(r.path, name).catch(() => {});
}

md.onProgress((p) => setPct(p.pct, p.msg));
md.onDone((d) => {
  if (!d.ok) { failed(d.error || 'Erro desconhecido.'); return; }
  setPct(100, 'Pronto');
  popup({
    kind: 'ok', title: 'Conversão concluída', text: 'O arquivo .md foi salvo em:', path: d.path,
    actions: [['Abrir pasta', false, () => { md.reveal(d.path); md.close(); }], ['OK', true, () => md.close()]],
  });
});

$('pick').addEventListener('click', pickFile);
$('urlForm').addEventListener('submit', (e) => {
  e.preventDefault();
  const url = $('url').value.trim();
  if (!/^https?:\/\/(www\.|m\.)?(youtube\.com\/|youtu\.be\/)/i.test(url)) { note('Cole um link do YouTube (youtube.com ou youtu.be).'); return; }
  start(url, url);
});
$('close').addEventListener('click', () => md.close());
window.addEventListener('keydown', (e) => {
  if (e.key !== 'Escape') return;
  if (!$('scrim').hidden) { $('scrim').hidden = true; return; }
  if ($('working').hidden) md.close();
});

// ---------------------------------------------------------------- extras: ffmpeg, the AI key
const CHECK = '<svg viewBox="0 0 24 24"><path d="M5 12.5l4.5 4.5L19 7.5"/></svg>';
const AI_NAMES = { claude: 'Claude', openai: 'ChatGPT', gemini: 'Gemini' };
const spinner = () => { const s = document.createElement('span'); s.className = 'mini-spin'; return s; };
const button = (label, primary, fn) => {
  const b = document.createElement('button');
  b.className = `btn small${primary ? ' primary' : ''}`;
  b.textContent = label;
  b.addEventListener('click', fn);
  return b;
};
const okBadge = (label) => { const s = document.createElement('span'); s.className = 'ok-badge'; s.innerHTML = CHECK; s.append(label); return s; };

function renderFf(st) {
  const act = $('ffAct');
  ffMsg('');
  if (st.state === 'ready' || st.ready) {
    act.replaceChildren(okBadge('Instalado'), button('Desinstalar', false, async () => { await md.removeFfmpeg(); renderFf({}); }));
  } else if (st.state === 'running' || st.running) {
    const busy = document.createElement('span'); busy.className = 'ex-busy-row';
    const t = document.createElement('small'); t.className = 'ex-busy'; t.textContent = st.msg || 'Baixando';
    busy.append(spinner(), t);
    act.replaceChildren(busy, button('Cancelar', false, () => md.cancelFfmpeg()));
  } else {
    act.replaceChildren(button('Instalar ffmpeg', true, () => { renderFf({ running: true, msg: 'Começando' }); md.installFfmpeg(); }));
    if (st.state === 'error') ffMsg(st.msg);
  }
  fit();
}
function ffMsg(text) { $('ffMsg').hidden = !text; $('ffMsg').textContent = text || ''; }

// the window ends right below the last card (it grows when the key form or a message opens)
function fit() {
  requestAnimationFrame(() => {
    if ($('choose').hidden) return;
    const bottom = $('exAi').getBoundingClientRect().bottom + $('choose').scrollTop;
    md.fit(Math.ceil(bottom + 18 + 1)); // the view's bottom padding + the border
  });
}

let aiProvider = null;
function renderAi(editing) {
  $('aiForm').hidden = !editing;
  const act = $('aiAct');
  if (editing) { act.replaceChildren(); setTimeout(() => $('aiKey').focus(), 0); }
  else if (aiProvider) act.replaceChildren(okBadge(AI_NAMES[aiProvider] || 'Pronta'), button('Alterar chave', false, () => { aiMsg(''); renderAi(true); }), removeButton());
  else act.replaceChildren(button('Adicionar chave', true, () => { aiMsg(''); renderAi(true); }));
  fit();
}
// "Remover chave": the first click asks ("Sim, remover", 4 s), the second deletes the encrypted key file (md-ai-clear)
function removeButton() {
  let timer = 0;
  const b = button('Remover chave', false, async () => {
    if (!b.classList.contains('confirm')) {
      b.classList.add('confirm'); b.textContent = 'Sim, remover';
      timer = setTimeout(() => { b.classList.remove('confirm'); b.textContent = 'Remover chave'; }, 4000);
      return;
    }
    clearTimeout(timer); b.disabled = true;
    await md.clearAiKey().catch(() => null);
    const s = await md.state().catch(() => null); // what is really saved now
    aiProvider = (s && s.ai) || null;
    renderAi(false);
    aiMsg(aiProvider ? 'Não deu para remover a chave. Tente de novo.' : 'Chave removida. As imagens voltam a virar só os metadados.', !!aiProvider);
  });
  b.classList.add('danger');
  return b;
}
function aiMsg(text, error) { $('aiMsg').hidden = !text; $('aiMsg').textContent = text || ''; $('aiMsg').classList.toggle('error', !!error); fit(); }

$('aiCancel').addEventListener('click', () => { $('aiKey').value = ''; aiMsg(''); renderAi(false); });
$('aiForm').addEventListener('submit', async (e) => {
  e.preventDefault();
  const key = $('aiKey').value.trim();
  if (!key) { aiMsg('Cole a chave da sua IA.', true); return; }
  $('aiSave').disabled = true; $('aiKey').disabled = true; $('aiCancel').disabled = true;
  aiMsg('Verificando a chave com a IA… (na primeira vez o Hawk instala o que ela precisa, ~30 s)');
  const r = await md.setAiKey(key).catch(() => null);
  $('aiSave').disabled = false; $('aiKey').disabled = false; $('aiCancel').disabled = false;
  if (r && r.ok) { aiProvider = r.provider; $('aiKey').value = ''; aiMsg(''); renderAi(false); return; }
  aiMsg((r && r.error) || 'Não deu para verificar a chave.', true);
});
md.onFfmpeg(renderFf);

// not ready yet (the private Python is still being prepared, or the function is off): say so
md.state().then((s) => {
  renderFf(s.ffmpeg || {});
  aiProvider = s.ai || null;
  renderAi(false);
  if (!s.on || !s.folder) note('Ligue o Conversor MarkItDown e escolha a pasta em Ajustes > Sistema.');
  else if (s.setup.state !== 'ready') note(s.setup.state === 'error' ? s.setup.msg : `Preparando o conversor: ${s.setup.pct}%`);
  fit();
  // a file dropped on Hawk ("Converter para MarkItDown", the Conversão de arquivos): straight to converting it
  if (s.pending) handOver(s.pending);
});
const handOver = (p) => { if (p) start(p, p.split(/[\\/]/).pop()); };
md.onFile(handOver);
md.onSetup((s) => note(s.state === 'ready' ? '' : s.state === 'error' ? s.msg : `Preparando o conversor: ${s.pct}% · ${s.msg}`));
