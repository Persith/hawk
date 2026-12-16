/* Hawk panel (src/renderer): Conversão de arquivos em tempo real (src-tauri/src/conv.rs).
   The shelf: dragging a file anywhere in Windows (or, with that off, over Hawk) opens the panel with "Jogue o
   arquivo aqui para convertê-lo"; let go somewhere else and it closes again. Dropped on Hawk:
     the Conversor MarkItDown on too -> two cards first: "outros formatos" or "MarkItDown (.md)"
     -> the analysis (what the file really is, conv.rs) -> not convertible (OK) / an engine missing (OK,
        Instalar Extensão) / the formats as cards -> converting -> done (OK, Abrir pasta) / error (OK, Tentar
        novamente). OK closes Hawk back to the notch. */
(() => {
  let convOn = false;
  let mdOn = false;
  let file = null;       // the dropped file's path
  let info = null;       // conv-analyze's answer
  let analysis = null;   // its promise
  let fmt = null;        // the format chosen
  let result = null;     // conv-done
  let dragging = false;  // a file is being dragged somewhere in Windows
  let dropped = false;
  let openedHere = false; // the shelf opened Hawk (closing it closes Hawk)
  let backTo = 'home';
  let leaveTimer = 0;

  const step = (name) => {
    document.querySelectorAll('#cv .cv-step').forEach((s) => { s.hidden = s.dataset.step !== name; });
    if (view === 'convert') fitPanel();
  };
  const current = () => { const s = document.querySelector('#cv .cv-step:not([hidden])'); return s ? s.dataset.step : null; };
  const busy = () => ['loading', 'working', 'choose', 'formats', 'need', 'done', 'error', 'blocked'].includes(current()) && view === 'convert' && expanded;

  // ---- the shelf
  function openShelf() {
    if (busy()) return; // a conversion on screen: a new drag does not interrupt it
    clearTimeout(leaveTimer);
    dropped = false;
    if (view !== 'convert') backTo = view;
    openedHere = !expanded;
    step('shelf');
    pinned = true;
    setView('convert');
    if (!expanded) setExpanded(true); // no keyboard taken: the user is dragging, not typing
  }
  function closeShelf() {
    if (dropped || current() !== 'shelf' || view !== 'convert') return;
    if (openedHere) setExpanded(false); else setView(backTo || 'home');
  }
  // OK: everything closes, back to the notch
  function closeAll() {
    file = null; info = null; result = null;
    setExpanded(false);
    setTimeout(() => step('shelf'), 700);
  }

  api.onConvDrag(({ phase, paths }) => {
    if (!convOn) return;
    if (phase === 'start') { dragging = true; openShelf(); return; }
    if (phase === 'enter') { clearTimeout(leaveTimer); if (current() !== 'shelf' || view !== 'convert' || !expanded) openShelf(); return; }
    if (phase === 'drop') {
      clearTimeout(leaveTimer);
      dragging = false;
      if (paths && paths.length) { dropped = true; take(paths[0]); }
      return;
    }
    // let go outside Hawk (anywhere mode), or the file left Hawk (over-Hawk mode): the shelf closes, unless the
    // drop is just behind (the button's release comes a moment before Hawk's drop)
    if (phase === 'end') { dragging = false; leaveTimer = setTimeout(closeShelf, 350); return; }
    if (phase === 'leave' && !dragging) leaveTimer = setTimeout(closeShelf, 400);
  });
  $('cvDrop').addEventListener('click', async () => {
    const p = await api.convPick();
    if (p) { dropped = true; take(p); }
  });

  // ---- a file: MarkItDown or other formats, then the analysis
  function take(path) {
    file = path;
    fmt = null;
    if (view !== 'convert') { backTo = view; setView('convert'); }
    if (!expanded) { pinned = true; setExpanded(true); }
    analysis = api.convAnalyze(path).catch(() => null);
    if (mdOn) {
      $('cvChooseFile').textContent = path.split(/[\\/]/).pop();
      step('choose');
      // the keyboard comes to Hawk (opened by a drag, it had none): Esc, or a click outside it, cancels
      chooseFocused = false;
      api.focus(true);
      // already focused (no "focus" event then, e.g. after the file dialog): counts too
      setTimeout(() => { if (choosing() && document.hasFocus()) chooseFocused = true; }, 250);
    } else showAnalysis();
  }
  // the two cards (MarkItDown or other formats): Esc or a click outside Hawk cancels and closes it
  let chooseFocused = false;
  const choosing = () => current() === 'choose' && view === 'convert' && expanded;
  window.addEventListener('focus', () => { if (choosing()) chooseFocused = true; });
  window.addEventListener('blur', () => { if (choosing() && chooseFocused) closeAll(); chooseFocused = false; });
  document.addEventListener('keydown', (e) => {
    if (e.key !== 'Escape' || !choosing()) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    closeAll();
  }, true);
  $('cvMd').addEventListener('click', () => { api.convToMd(file); closeAll(); });
  $('cvOther').addEventListener('click', showAnalysis);

  async function showAnalysis() {
    step('loading');
    // a short moment at least, so the step is seen and the panel does not flicker
    const [r] = await Promise.all([analysis, new Promise((ok) => setTimeout(ok, 350))]);
    info = r;
    if (!r) { $('cvErrorText').textContent = 'Não deu para ler o arquivo.'; step('error'); return; }
    if (!r.ok) {
      $('cvBlockedText').textContent = r.reason === 'blocked'
        ? `"${r.name}" é um programa ou arquivo do sistema. Esses não são convertidos.`
        : `"${r.name}"${r.label ? ` (${r.label})` : ''} não é de um tipo que o Hawk sabe converter.`;
      step('blocked');
      return;
    }
    if (r.need && r.need.id) { askEngine(r.need.id); return; }
    renderFormats(r);
    step('formats');
  }

  function askEngine(id) {
    info = info || {};
    info.needId = id;
    const mb = typeof convEngineSize === 'function' ? convEngineSize(id) : 0;
    const name = (typeof convEngineName === 'function' && convEngineName(id)) || (info.need && info.need.name) || id;
    $('cvNeedText').textContent = `Para converter "${info.name || 'este arquivo'}", o Hawk precisa da extensão ${name}${mb ? ` (~${mb} MB, baixada uma vez)` : ''}. Depois de baixar, ela funciona sem internet.`;
    step('need');
  }
  $('cvInstall').addEventListener('click', () => {
    const id = info && info.needId;
    step('shelf');
    if (id && typeof convShowEngine === 'function') convShowEngine(id);
  });

  // ---- the formats, as cards in groups (a card that needs a missing engine says which)
  function renderFormats(r) {
    $('cvFile').textContent = r.name;
    $('cvKind').textContent = r.label;
    const groups = new Map();
    r.formats.forEach((f) => { if (!groups.has(f.group)) groups.set(f.group, []); groups.get(f.group).push(f); });
    $('cvGroups').replaceChildren(...[...groups].map(([name, list]) => {
      const sec = document.createElement('section');
      sec.className = 'cv-group';
      const h = Object.assign(document.createElement('h5'), { textContent: name });
      const grid = document.createElement('div');
      grid.className = 'cv-grid';
      grid.append(...list.map((f) => {
        const b = document.createElement('button');
        b.className = `cv-fmt${f.missing.length ? ' locked' : ''}`;
        const t = Object.assign(document.createElement('b'), { textContent: f.fmt.toUpperCase() });
        b.append(t);
        if (f.missing.length) {
          const s = Object.assign(document.createElement('small'), { textContent: `precisa de ${(typeof convEngineName === 'function' && convEngineName(f.missing[0])) || f.missing[0]}` });
          b.append(s);
          b.title = 'Falta uma extensão: clique para ver';
          b.addEventListener('click', () => askEngine(f.missing[0]));
        } else b.addEventListener('click', () => run(f.fmt));
        return b;
      }));
      sec.append(h, grid);
      return sec;
    }));
  }

  // ---- converting
  async function run(f) {
    fmt = f;
    $('cvWorkTitle').textContent = `Convertendo para ${f.toUpperCase()}`;
    $('cvWorkMsg').textContent = 'Começando';
    step('working');
    const r = await api.convConvert(file, f).catch(() => null);
    if (r && r.missing) { askEngine(r.missing); return; }
    if (!r || !r.ok) { $('cvErrorText').textContent = (r && r.error) || 'Não deu para começar a conversão.'; step('error'); }
  }
  api.onConvProgress(({ msg }) => { if (current() === 'working') $('cvWorkMsg').textContent = msg || ''; });
  api.onConvDone((d) => {
    result = d;
    if (d.ok) {
      $('cvDoneText').textContent = d.isDir ? `As imagens estão na pasta "${d.name}".` : `"${d.name}" está na pasta dos arquivos convertidos.`;
      step('done');
    } else {
      $('cvErrorText').textContent = d.error || 'A conversão parou sem dizer por quê.';
      step('error');
    }
    // the result arrives with Hawk closed (the panel was closed meanwhile): it opens to show it
    if (!expanded) { pinned = true; setView('convert'); setExpanded(true); }
  });
  $('cvRetry').addEventListener('click', () => { if (file && fmt) run(fmt); else showAnalysis(); });
  $('cvReveal').addEventListener('click', () => { if (result && result.path) api.convReveal(result.path); closeAll(); });
  document.querySelectorAll('#cv [data-act="close"]').forEach((b) => b.addEventListener('click', closeAll));

  // the screen from the full menu (card "Converter arquivo"): the shelf, to click and pick a file
  window.openConvert = () => { backTo = view === 'convert' ? 'home' : view; openedHere = !expanded; step('shelf'); pinned = true; setView('convert'); if (!expanded) setExpanded(true); };
  window.convEnabled = () => convOn;

  api.onSettings((s) => {
    convOn = s.convert === true && !!s.convFolder;
    mdOn = s.markitdown === true && !!s.mdFolder;
  });
})();
