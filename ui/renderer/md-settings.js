/* Hawk panel (src/renderer): Ajustes > Sistema > Conversor MarkItDown (src-tauri/src/markitdown.rs).
   Turning it on needs a folder for the .md files first: "Criar pasta do Hawk" (Documentos\MDs do Hawk) or
   "Selecionar pasta". Then Hawk prepares the converter once (its own Python + MarkItDown, downloaded) and
   shows the progress here; when ready, the O tab (or its card) opens the converter. */

let mdOn = false;
let mdFolderNow = null;
let mdSetupNow = { state: 'idle', pct: 0, msg: '' };

const shortPath = (p) => (p && p.length > 46 ? `…${p.slice(-44)}` : p || '');

function renderMd() {
  $('mdSwitch').checked = mdOn && !!mdFolderNow;
  const box = $('mdStatus');
  const showStatus = mdOn && !!mdFolderNow;
  box.hidden = !showStatus;
  if (showStatus) {
    const s = mdSetupNow;
    const running = s.state === 'running';
    $('mdProgress').hidden = !running;
    $('mdBar').style.width = `${Math.max(3, s.pct || 0)}%`;
    $('mdReadyBtns').hidden = running;
    $('mdText').textContent = running ? `Preparando o conversor (só desta vez): ${s.pct}% · ${s.msg}`
      : s.state === 'error' ? `${s.msg} Desligue e ligue de novo para tentar outra vez.`
      : s.state === 'ready' ? `Pronto: a aba O (ou o card MarkItDown) abre o conversor. Os .md vão para ${shortPath(mdFolderNow)}`
      : 'Preparando…';
    $('mdText').title = mdFolderNow || '';
    const venvBox = $('mdVenvBox');
    if (venvBox) {
      const needVenv = s.state === 'error' && !!s.missingVenv && !!s.distroCmd;
      venvBox.hidden = !needVenv;
      if (needVenv && $('mdVenvCmd')) $('mdVenvCmd').textContent = s.distroCmd;
    }
  }
  if (view === 'settings') fitPanel();
}

if ($('mdVenvCopy')) {
  $('mdVenvCopy').addEventListener('click', (e) => {
    e.preventDefault();
    if (mdSetupNow && mdSetupNow.distroCmd && api.pickerCopy) api.pickerCopy(mdSetupNow.distroCmd);
  });
}
if ($('mdVenvInstall') && api.mdVenvInstall) {
  $('mdVenvInstall').addEventListener('click', async (e) => {
    e.preventDefault();
    const r = await api.mdVenvInstall().catch(() => null);
    if (r && !r.ok && r.error) { mdSetupNow = { state: 'error', pct: 0, msg: r.error }; renderMd(); }
  });
}

async function chooseMdFolder(create) {
  const r = await api.mdFolder(create);
  if (!r || !r.ok) return;
  mdFolderNow = r.path;
  $('mdFolderBox').hidden = true;
  mdOn = true;
  api.setSetting('markitdown', true); // prepares the converter (once)
  renderMd();
}

$('mdSwitch').addEventListener('change', (e) => {
  if (e.target.checked) {
    if (!mdFolderNow) {
      // a folder first: the switch stays off until one is chosen
      e.target.checked = false;
      $('mdFolderBox').hidden = false;
      if (view === 'settings') fitPanel();
      return;
    }
    mdOn = true;
    api.setSetting('markitdown', true);
  } else {
    mdOn = false;
    $('mdFolderBox').hidden = true;
    api.setSetting('markitdown', false);
  }
  renderMd();
});
$('mdCreate').addEventListener('click', (e) => { e.preventDefault(); chooseMdFolder(true); });
$('mdChoose').addEventListener('click', (e) => { e.preventDefault(); chooseMdFolder(false); });
$('mdChange').addEventListener('click', (e) => { e.preventDefault(); chooseMdFolder(false); });

api.onSettings((s) => {
  mdOn = s.markitdown === true;
  mdFolderNow = s.mdFolder || null;
  renderMd();
});
if (api.onMdSetup) api.onMdSetup((s) => { mdSetupNow = s; renderMd(); });
if (api.mdState) api.mdState().then((st) => { mdSetupNow = st.setup; mdOn = st.on; mdFolderNow = st.folder; renderMd(); }).catch(() => {});
