/* Hawk panel (ui/renderer): Atualização Automática (src-tauri/src/updater.rs).
   Notch overlay on the collapsed island when an update is available/downloading/installing, plus
   the Atualizações section inside Ajustes -> Geral. */
(() => {
  if (typeof api === 'undefined' || !api) return;

  let upd = {
    state: 'none', // 'none' | 'checking' | 'available' | 'downloading' | 'installing' | 'error'
    current: '2.0.0',
    version: '',
    notes: '',
    progress: 0,
    error: '',
    hidden: false,
    autoCheck: true,
  };
  let notchErrorDismissed = false;

  // Exposed for Ajustes -> Geral card subtitle
  window.updateCardSummary = () => {
    if (upd.state === 'available' && upd.version) return `Versão ${upd.version} disponível`;
    if (upd.state === 'downloading') return `Baixando ${Math.round((Number(upd.progress) || 0) * 100)}%`;
    if (upd.state === 'installing') return 'Instalando atualização…';
    return '';
  };

  function ensureNotchOverlay() {
    if (typeof island === 'undefined' || !island) return null;
    let box = document.getElementById('updateNotch');
    if (box) return box;

    box = document.createElement('div');
    box.className = 'update-notch';
    box.id = 'updateNotch';
    box.setAttribute('aria-live', 'polite');

    const title = document.createElement('b');
    title.className = 'upd-title';
    title.id = 'updNotchTitle';

    const progressTrack = document.createElement('div');
    progressTrack.className = 'upd-progress';
    progressTrack.id = 'updNotchProgress';
    progressTrack.hidden = true;
    const progressFill = document.createElement('i');
    progressFill.id = 'updNotchBar';
    progressTrack.appendChild(progressFill);

    const actions = document.createElement('div');
    actions.className = 'upd-actions';
    actions.id = 'updNotchActions';

    const btnInstall = document.createElement('button');
    btnInstall.type = 'button';
    btnInstall.className = 'upd-btn primary';
    btnInstall.id = 'updNotchInstall';
    btnInstall.textContent = 'Atualizar';

    const btnLater = document.createElement('button');
    btnLater.type = 'button';
    btnLater.className = 'upd-btn';
    btnLater.id = 'updNotchLater';
    btnLater.textContent = 'Depois';

    const btnDismissErr = document.createElement('button');
    btnDismissErr.type = 'button';
    btnDismissErr.className = 'upd-btn';
    btnDismissErr.id = 'updNotchDismiss';
    btnDismissErr.textContent = 'Fechar';
    btnDismissErr.hidden = true;

    actions.append(btnInstall, btnLater, btnDismissErr);
    box.append(title, progressTrack, actions);
    island.appendChild(box);

    // Prevent clicks on notch update controls from expanding the panel
    box.addEventListener('pointerdown', (e) => e.stopPropagation());
    btnInstall.addEventListener('click', (e) => {
      e.stopPropagation();
      notchErrorDismissed = false;
      if (api.updateInstall) api.updateInstall();
    });
    btnLater.addEventListener('click', (e) => {
      e.stopPropagation();
      if (api.updateLater) api.updateLater();
    });
    btnDismissErr.addEventListener('click', (e) => {
      e.stopPropagation();
      notchErrorDismissed = true;
      renderNotch();
    });

    return box;
  }

  function ensureSettingsSection() {
    let group = document.getElementById('updateSettingsGroup');
    if (group) return group;

    const geralPane = document.querySelector('#setSub .set-pane[data-pane="geral"]');
    if (!geralPane) return null;

    group = document.createElement('div');
    group.className = 'set-group upd-settings-group';
    group.id = 'updateSettingsGroup';

    const header = document.createElement('h4');
    header.className = 'upd-set-head';
    header.textContent = 'Atualizações';

    const versionRow = document.createElement('div');
    versionRow.className = 'set-row size-row upd-status-row';
    const textWrap = document.createElement('span');
    const verTitle = document.createElement('span');
    verTitle.id = 'updInstalledText';
    verTitle.textContent = 'Versão instalada: 2.0.0';
    const stateSub = document.createElement('small');
    stateSub.id = 'updStatusText';
    stateSub.textContent = 'Você está na versão mais nova';
    textWrap.append(verTitle, stateSub);

    const btnsWrap = document.createElement('span');
    btnsWrap.className = 'upd-set-btns';

    const btnCheck = document.createElement('button');
    btnCheck.type = 'button';
    btnCheck.className = 'size-open';
    btnCheck.id = 'updBtnCheck';
    btnCheck.textContent = 'Procurar agora';

    const btnInstall = document.createElement('button');
    btnInstall.type = 'button';
    btnInstall.className = 'size-open upd-set-install';
    btnInstall.id = 'updBtnInstall';
    btnInstall.textContent = 'Atualizar';
    btnInstall.hidden = true;

    btnsWrap.append(btnCheck, btnInstall);
    versionRow.append(textWrap, btnsWrap);

    const progRow = document.createElement('div');
    progRow.className = 'upd-set-progress-wrap';
    progRow.id = 'updSetProgressWrap';
    progRow.hidden = true;
    const progTrack = document.createElement('div');
    progTrack.className = 'upd-progress upd-set-progress';
    const progFill = document.createElement('i');
    progFill.id = 'updSetProgressBar';
    progTrack.appendChild(progFill);
    progRow.appendChild(progTrack);

    const notesBox = document.createElement('div');
    notesBox.className = 'upd-notes';
    notesBox.id = 'updNotesBox';
    notesBox.hidden = true;

    const autoRow = document.createElement('label');
    autoRow.className = 'set-row';
    const autoSpan = document.createElement('span');
    autoSpan.textContent = 'Procurar atualizações sozinho';
    const autoInput = document.createElement('input');
    autoInput.type = 'checkbox';
    autoInput.className = 'switch';
    autoInput.setAttribute('role', 'switch');
    autoInput.id = 'updAutoSwitch';
    autoInput.checked = true;
    autoRow.append(autoSpan, autoInput);

    group.append(header, versionRow, progRow, notesBox, autoRow);

    const actionsEl = geralPane.querySelector('.set-actions');
    if (actionsEl) geralPane.insertBefore(group, actionsEl);
    else geralPane.appendChild(group);

    btnCheck.addEventListener('click', () => {
      if (api.updateCheck) api.updateCheck();
    });
    btnInstall.addEventListener('click', () => {
      notchErrorDismissed = false;
      if (api.updateInstall) api.updateInstall();
    });
    autoInput.addEventListener('change', () => {
      if (api.updateAuto) api.updateAuto(!!autoInput.checked);
    });

    return group;
  }

  function renderNotch() {
    const box = ensureNotchOverlay();
    if (!box || typeof island === 'undefined' || !island) return;

    const isExpanded = typeof expanded !== 'undefined' && !!expanded;
    const activeError = upd.state === 'error' && !notchErrorDismissed;
    const shouldShow =
      !isExpanded &&
      !island.classList.contains('water-due') &&
      ((upd.state === 'available' && !upd.hidden) ||
        upd.state === 'downloading' ||
        upd.state === 'installing' ||
        activeError);

    if (!shouldShow) {
      if (island.classList.contains('update-due')) {
        island.classList.remove('update-due');
      }
      return;
    }

    const title = document.getElementById('updNotchTitle');
    const prog = document.getElementById('updNotchProgress');
    const bar = document.getElementById('updNotchBar');
    const actions = document.getElementById('updNotchActions');
    const btnInstall = document.getElementById('updNotchInstall');
    const btnLater = document.getElementById('updNotchLater');
    const btnDismiss = document.getElementById('updNotchDismiss');

    if (upd.state === 'available') {
      title.textContent = `Hawk ${upd.version} disponível`;
      prog.hidden = true;
      actions.hidden = false;
      btnInstall.hidden = false;
      btnLater.hidden = false;
      btnDismiss.hidden = true;
    } else if (upd.state === 'downloading') {
      const pct = Math.min(100, Math.max(0, Math.round((Number(upd.progress) || 0) * 100)));
      title.textContent = `Baixando… ${pct}%`;
      prog.hidden = false;
      bar.style.transform = `scaleX(${(pct / 100).toFixed(3)})`;
      actions.hidden = true;
    } else if (upd.state === 'installing') {
      title.textContent = 'Instalando… o Hawk vai reiniciar';
      prog.hidden = true;
      actions.hidden = true;
    } else if (activeError) {
      title.textContent = upd.error || 'Não deu para baixar a atualização.';
      prog.hidden = true;
      actions.hidden = false;
      btnInstall.hidden = true;
      btnLater.hidden = true;
      btnDismiss.hidden = false;
    }

    if (!island.classList.contains('update-due')) {
      island.classList.remove('peeking', 'peek-volume', 'bt-peeking');
      island.classList.add('update-due');
    }
  }

  function renderSettings() {
    const group = ensureSettingsSection();
    if (!group) return;

    const cur = upd.current || '2.0.0';
    document.getElementById('updInstalledText').textContent = `Versão instalada: ${cur}`;

    const statusEl = document.getElementById('updStatusText');
    const btnCheck = document.getElementById('updBtnCheck');
    const btnInstall = document.getElementById('updBtnInstall');
    const progWrap = document.getElementById('updSetProgressWrap');
    const progBar = document.getElementById('updSetProgressBar');
    const notesBox = document.getElementById('updNotesBox');
    const autoSwitch = document.getElementById('updAutoSwitch');

    if (typeof upd.autoCheck === 'boolean') {
      autoSwitch.checked = upd.autoCheck;
    }

    const pct = Math.min(100, Math.max(0, Math.round((Number(upd.progress) || 0) * 100)));
    statusEl.classList.remove('upd-err');

    if (upd.state === 'checking') {
      statusEl.textContent = 'Procurando…';
      btnCheck.disabled = true;
      btnInstall.hidden = true;
      progWrap.hidden = true;
    } else if (upd.state === 'available') {
      statusEl.textContent = `Versão ${upd.version} disponível`;
      btnCheck.disabled = false;
      btnInstall.hidden = false;
      btnInstall.disabled = false;
      progWrap.hidden = true;
    } else if (upd.state === 'downloading') {
      statusEl.textContent = `Baixando… ${pct}%`;
      btnCheck.disabled = true;
      btnInstall.hidden = true;
      progWrap.hidden = false;
      progBar.style.transform = `scaleX(${(pct / 100).toFixed(3)})`;
    } else if (upd.state === 'installing') {
      statusEl.textContent = 'Instalando… o Hawk vai reiniciar';
      btnCheck.disabled = true;
      btnInstall.hidden = true;
      progWrap.hidden = true;
    } else if (upd.state === 'error') {
      statusEl.textContent = upd.error || 'Não deu para baixar a atualização. Tente de novo mais tarde.';
      statusEl.classList.add('upd-err');
      btnCheck.disabled = false;
      btnInstall.hidden = !upd.version;
      btnInstall.disabled = false;
      progWrap.hidden = true;
    } else {
      statusEl.textContent = 'Você está na versão mais nova';
      btnCheck.disabled = false;
      btnInstall.hidden = true;
      progWrap.hidden = true;
    }

    const notes = String(upd.notes || '').trim();
    const showNotes = !!notes && (upd.state === 'available' || upd.state === 'downloading' || upd.state === 'installing' || (upd.state === 'error' && !!upd.version));
    notesBox.hidden = !showNotes;
    if (showNotes) {
      notesBox.textContent = notes;
    } else {
      notesBox.textContent = '';
    }

    if (typeof view !== 'undefined' && view === 'settings') {
      if (typeof window.getSettingsSub === 'function' && window.getSettingsSub() === 'geral') {
        if (typeof fitPanel === 'function') fitPanel();
      } else if (typeof window.renderSettingsCards === 'function') {
        window.renderSettingsCards();
      }
    }
  }

  function applyUpdateState(next) {
    if (!next || typeof next !== 'object') return;
    if (next.state && next.state !== 'error') {
      notchErrorDismissed = false;
    }
    upd = { ...upd, ...next };
    renderSettings();
    renderNotch();
  }

  ensureNotchOverlay();
  ensureSettingsSection();

  if (api.onUpdate) {
    api.onUpdate(applyUpdateState);
  }
  if (api.updateState) {
    api.updateState().then(applyUpdateState).catch(() => {});
  }

  if (typeof island !== 'undefined' && island) {
    new MutationObserver(() => renderNotch()).observe(island, {
      attributes: true,
      attributeFilter: ['class'],
    });
  }
})();
