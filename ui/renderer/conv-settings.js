/* Hawk panel (src/renderer): Ajustes > Sistema > Conversão de arquivos em tempo real (src-tauri/src/conv.rs and
   conv_engines.rs). Turning it on asks for the results' folder first ("Criar pasta Arquivos convertidos" or
   "Selecionar pasta"), like the Conversor MarkItDown. Then: open on any file drag (or only over Hawk), the folder,
   and the engines, each downloaded on demand ("Baixar", with its progress) and removable ("Remover").
   "Instalar Extensão" on the conversion screen comes here: the engine it needs is scrolled to and outlined. */
(() => {
  let on = false;
  let folderNow = null;
  let engines = [];
  const live = {}; // id -> { state, pct, msg } while downloading
  const NAMES = {}; // id -> name (convert.js uses it)

  const shortPath = (p) => (p && p.length > 46 ? `…${p.slice(-44)}` : p || '');
  const btn = (label, cls, fn) => {
    const b = document.createElement('button');
    b.className = `size-open${cls ? ` ${cls}` : ''}`;
    b.textContent = label;
    b.addEventListener('click', (e) => { e.preventDefault(); fn(); });
    return b;
  };

  function renderEngines() {
    const box = $('convEngines');
    box.replaceChildren(...engines.map((e) => {
      NAMES[e.id] = e.name;
      const row = document.createElement('div');
      row.className = 'conv-eng';
      row.dataset.engine = e.id;
      const text = document.createElement('div');
      text.className = 'conv-eng-text';
      const b = document.createElement('b');
      b.textContent = e.name;
      const s = document.createElement('small');
      s.textContent = e.what + (e.mb ? ` · ~${e.mb} MB` : '');
      text.append(b, s);
      const side = document.createElement('div');
      side.className = 'conv-eng-side';
      const st = live[e.id];
      if (e.builtin && e.distroCmd === undefined) {
        side.append(Object.assign(document.createElement('span'), { className: 'conv-ok', textContent: 'Já vem no Windows' }));
      } else if (e.builtin) {
        if (e.ready) {
          side.append(Object.assign(document.createElement('span'), { className: 'conv-ok', textContent: 'Instalado (Tesseract)' }));
        } else {
          if (e.distroCmd) text.append(Object.assign(document.createElement('small'), { textContent: e.distroCmd }));
          if (e.distroCmd && api.pickerCopy) side.append(btn('Copiar', '', () => api.pickerCopy(e.distroCmd)));
          if (api.convDistroInstall) {
            side.append(btn('Instalar (pede senha)', 'primary', async () => {
              live[e.id] = { state: 'running', pct: 50, msg: 'Instalando pacote…' };
              renderEngines();
              const r = await api.convDistroInstall(e.id).catch(() => null);
              delete live[e.id];
              if (r && !r.ok && r.error) live[e.id] = { state: 'error', msg: r.error };
              refresh();
            }));
          }
        }
      } else if (st && st.state === 'running') {
        const bar = document.createElement('div');
        bar.className = 'md-progress';
        const i = document.createElement('i');
        i.style.width = `${Math.max(3, st.pct || 0)}%`;
        bar.append(i);
        const msg = Object.assign(document.createElement('small'), { textContent: st.msg || 'Baixando' });
        const wrap = document.createElement('div');
        wrap.className = 'conv-eng-run';
        wrap.append(bar, msg);
        side.append(wrap, btn('Cancelar', '', () => api.convCancel()));
      } else if (e.ready) {
        side.append(Object.assign(document.createElement('span'), { className: 'conv-ok', textContent: e.shared ? 'Instalado (o do MarkItDown)' : 'Instalado' }));
        if (!e.shared) side.append(btn('Remover', 'danger', async () => { await api.convRemove(e.id); refresh(); }));
      } else if (e.canDownload === false && e.distroCmd) {
        text.append(Object.assign(document.createElement('small'), { textContent: e.distroCmd }));
        if (api.pickerCopy) side.append(btn('Copiar', '', () => api.pickerCopy(e.distroCmd)));
        if (api.convDistroInstall) {
          side.append(btn('Instalar (pede senha)', 'primary', async () => {
            live[e.id] = { state: 'running', pct: 50, msg: 'Instalando pacote…' };
            renderEngines();
            const r = await api.convDistroInstall(e.id).catch(() => null);
            delete live[e.id];
            if (r && !r.ok && r.error) live[e.id] = { state: 'error', msg: r.error };
            refresh();
          }));
        }
      } else {
        side.append(btn('Baixar', 'primary', () => { live[e.id] = { state: 'running', pct: 0, msg: 'Começando' }; renderEngines(); api.convInstall(e.id); }));
      }
      if (st && st.state === 'error') {
        text.append(Object.assign(document.createElement('small'), { className: 'conv-err', textContent: st.msg }));
      }
      row.append(text, side);
      return row;
    }));
  }

  function render() {
    const ready = on && !!folderNow;
    $('convSwitch').checked = ready;
    $('convBox').hidden = !ready;
    if (ready) {
      $('convFolderText').textContent = `Os arquivos convertidos vão para ${shortPath(folderNow)}`;
      $('convFolderText').title = folderNow || '';
      renderEngines();
    }
    if (view === 'settings') fitPanel();
  }

  async function refresh() {
    const st = await api.convState().catch(() => null);
    if (!st) return;
    folderNow = st.folder || null;
    engines = st.engines || [];
    render();
  }

  async function chooseFolder(create) {
    const r = await api.convFolder(create);
    if (!r || !r.ok) return;
    folderNow = r.path;
    $('convFolderBox').hidden = true;
    on = true;
    api.setSetting('convert', true);
    refresh();
  }
  $('convSwitch').addEventListener('change', (e) => {
    if (e.target.checked && !folderNow) {
      e.target.checked = false;
      $('convFolderBox').hidden = false;
      if (view === 'settings') fitPanel();
      return;
    }
    on = e.target.checked;
    if (!on) $('convFolderBox').hidden = true;
    api.setSetting('convert', on);
    if (on) refresh(); else render();
  });
  $('convCreate').addEventListener('click', (e) => { e.preventDefault(); chooseFolder(true); });
  $('convChoose').addEventListener('click', (e) => { e.preventDefault(); chooseFolder(false); });
  $('convChange').addEventListener('click', async (e) => {
    e.preventDefault();
    const r = await api.convFolder(false);
    if (r && r.ok) { folderNow = r.path; render(); }
  });

  api.onSettings((s) => { on = s.convert === true; folderNow = s.convFolder || null; render(); });
  api.onConvEngine((s) => {
    live[s.id] = s;
    if (s.state !== 'running') { delete live[s.id]; if (s.state === 'error') live[s.id] = s; refresh(); return; }
    const row = document.querySelector(`.conv-eng[data-engine="${s.id}"]`);
    const bar = row && row.querySelector('.md-progress i');
    if (bar) { bar.style.width = `${Math.max(3, s.pct || 0)}%`; row.querySelector('.conv-eng-run small').textContent = s.msg || ''; }
    else renderEngines();
  });
  refresh();

  window.convEngineName = (id) => NAMES[id] || id;
  window.convEngineSize = (id) => { const e = engines.find((x) => x.id === id); return e ? e.mb : 0; };
  // "Instalar Extensão": Ajustes, the Conversão sub-screen open, the engine scrolled to and outlined
  window.convShowEngine = async (id) => {
    pinned = true;
    if (typeof window.enterSettings === 'function') window.enterSettings('convert');
    else {
      setView('settings');
      if (typeof openSettingsSub === 'function') openSettingsSub('convert');
    }
    if (!expanded) setExpanded(true);
    await refresh();
    // the sub-screen opens and the panel grows first; then the row is brought into view (again once all settled)
    const show = (outline) => {
      const row = document.querySelector(`.conv-eng[data-engine="${id}"]`);
      if (!row) return;
      if (outline) { document.querySelectorAll('.conv-eng.hl').forEach((r) => r.classList.remove('hl')); row.classList.add('hl'); }
      const list = document.querySelector('.settings');
      const r = row.getBoundingClientRect();
      const box = list.getBoundingClientRect();
      list.scrollTo({ top: list.scrollTop + (r.top - box.top) - (box.height - r.height) / 2 });
    };
    setTimeout(() => show(true), 450);
    [1000, 1700, 2600].forEach((ms) => setTimeout(() => show(false), ms));
  };
})();
