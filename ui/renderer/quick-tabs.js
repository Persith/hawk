/* Hawk panel (src/renderer): "Personalizar atalhos do menu rápido" (Ajustes → Geral e aparência).
   Controls the 6 quick-tab slots (T, Y, U, I, O, P) in the bottom bar and their keys in keyboard mode. */
(() => {
  const QUICK_KEYS = ['T', 'Y', 'U', 'I', 'O', 'P'];
  const DEFAULT_QUICK_TABS = ['claude', 'antigravity', 'music', 'whatsapp', 'markitdown', 'timer'];

  const SVG = (body) => `<svg viewBox="0 0 24 24" aria-hidden="true">${body}</svg>`;
  const TAB_SVG = (body) => `<svg class="tab-ico" viewBox="0 0 24 24" aria-hidden="true">${body}</svg>`;

  const QUICK_SERVICES = [
    { id: 'claude', title: 'Claude Code', label: 'Claude', view: 'claude', color: '#e8743b',
      icon: () => '<img class="tab-logo" src="icons/claude.svg" alt="">',
      active: () => isServiceOn('claude') && !document.body.classList.contains('no-claude'),
      run: () => { pinned = true; setView('claude'); } },
    { id: 'antigravity', title: 'Antigravity', label: 'Antigravity', view: 'antigravity', color: '#4b85f8',
      icon: () => '<img class="tab-logo" src="icons/antigravity-tab.svg" alt="">',
      active: () => isServiceOn('antigravity') && !document.body.classList.contains('no-ag'),
      run: () => { pinned = true; setView('antigravity'); } },
    { id: 'chatgpt', title: 'GPT Codex', label: 'Codex', view: 'codex', color: '#10a37f',
      icon: () => '<img class="tab-logo" src="icons/chatgpt.svg" alt="">',
      active: () => isServiceOn('chatgpt') && !document.body.classList.contains('no-gpt'),
      run: () => { pinned = true; setView('codex'); } },
    { id: 'music', title: 'Música', label: 'Música', view: 'music', color: '#3d63dd',
      icon: () => SVG('<path d="M9 18V5l12-2v13" fill="none" stroke-width="2"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/>'),
      active: () => isServiceOn('music'),
      run: () => { pinned = true; setView('music'); } },
    { id: 'whatsapp', title: 'WhatsApp', label: '', iconOnly: true, color: '#1daa61',
      icon: () => '<i class="wa-logo" aria-hidden="true"></i>',
      active: () => isServiceOn('whatsapp') && !document.body.classList.contains('no-wa'),
      run: () => api.openWhatsApp() },
    { id: 'markitdown', title: 'Conversor MarkItDown', label: '', iconOnly: true, color: '#8b6cf6',
      icon: () => TAB_SVG('<path class="fill" d="M6 2h8.5L20 7.5V20a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2z"/><path class="cut" d="M7.5 17.5v-6l2.25 2.75L12 11.5v6M16 11.5v6m-2-2 2 2 2-2"/>'),
      active: () => isServiceOn('markitdown'),
      run: () => openWindow('markdown') },
    { id: 'timer', title: 'Temporizador', label: 'Temporizador', view: 'timer', color: '#ffc53d',
      icon: () => TAB_SVG('<rect class="fill" x="9.5" y="1.5" width="5" height="3" rx="1"/><path class="fill" d="M17.6 5.6l1.4-1.4 1.6 1.6-1.4 1.4z"/><circle class="fill" cx="12" cy="13.5" r="8.5"/><path class="cut" d="M12 13.5V9M12 13.5l3 2"/>'),
      active: () => isServiceOn('timer'),
      run: () => { if (typeof openTimerView === 'function') openTimerView(); else { pinned = true; setView('timer'); } } },
    { id: 'ambient', title: 'Sons Ambientes', label: 'Sons', view: 'sounds', color: '#9d9bff',
      icon: () => SVG('<path d="M4 13a8 8 0 0 1 16 0" fill="none" stroke-width="2" stroke-linecap="round"/><rect x="3" y="13" width="4.5" height="7" rx="1.8"/><rect x="16.5" y="13" width="4.5" height="7" rx="1.8"/>'),
      active: () => isServiceOn('ambient'),
      run: () => { if (typeof openSoundsView === 'function') openSoundsView(); } },
    { id: 'water', title: 'Lembrete de Água', label: 'Água', view: 'water', color: '#3d9bff',
      icon: () => SVG('<path d="M12 2.5c3.6 4.4 6.5 8.2 6.5 11.6a6.5 6.5 0 0 1-13 0C5.5 10.7 8.4 6.9 12 2.5z" fill="none" stroke-width="2" stroke-linejoin="round"/>'),
      active: () => isServiceOn('water'),
      run: () => { if (typeof openWaterView === 'function') openWaterView(); } },
    { id: 'notes', title: 'Notas e A Fazer', label: 'Notas', view: 'notes', color: '#D8B006',
      icon: () => SVG('<path d="M6 3.5h9l3.5 3.5v13.5H6z" fill="none" stroke-width="2" stroke-linejoin="round"/><path d="M9 11h6M9 15h4" fill="none" stroke-width="2" stroke-linecap="round"/>'),
      active: () => isServiceOn('notes'),
      run: () => { if (typeof openNotes === 'function') openNotes(); } },
    { id: 'shot', title: 'Captura de Tela', label: 'Captura', color: '#64d2ff',
      icon: () => SVG('<path d="M4 8.5A1.5 1.5 0 0 1 5.5 7h2l1.5-2h6l1.5 2h2A1.5 1.5 0 0 1 20 8.5v9a1.5 1.5 0 0 1-1.5 1.5h-13A1.5 1.5 0 0 1 4 17.5z" fill="none" stroke-width="2" stroke-linejoin="round"/><circle cx="12" cy="13" r="3.4" fill="none" stroke-width="2"/>'),
      active: () => isServiceOn('shot'),
      run: () => panelOff(() => api.shotToggle && api.shotToggle()) },
    { id: 'picker', title: 'Coletor de Cor', label: 'Cor', color: '#ff6b9a',
      icon: () => SVG('<path d="m14.5 4.5 5 5M17 2l5 5-3 3-5-5z" fill="none" stroke-width="2" stroke-linejoin="round"/><path d="m14 7-9.5 9.5L3 21l4.5-1.5L17 10" fill="none" stroke-width="2" stroke-linejoin="round"/>'),
      active: () => isServiceOn('picker') && (!window.fmFlags || window.fmFlags.colorPicker !== false),
      run: () => panelOff(() => api.pickerToggle && api.pickerToggle()) },
    { id: 'ocr', title: 'Coletor de Texto', label: 'Texto', color: '#ffd60a',
      icon: () => SVG('<path d="M4 7V4h3M17 4h3v3M20 17v3h-3M7 20H4v-3" fill="none" stroke-width="2" stroke-linecap="round"/><path d="M8.5 9h7M12 9v7" fill="none" stroke-width="2.2" stroke-linecap="round"/>'),
      active: () => isServiceOn('ocr') && (!window.fmFlags || window.fmFlags.textGrab !== false),
      run: () => panelOff(() => api.ocrToggle && api.ocrToggle()) },
    { id: 'convert', title: 'Conversão de Arquivos', label: 'Converter', view: 'convert', color: '#30d158',
      icon: () => SVG('<path d="M4 7h11M11 3l4 4-4 4M20 17H9M13 13l-4 4 4 4" fill="none" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>'),
      active: () => isServiceOn('convert') && (typeof convEnabled !== 'function' || convEnabled()),
      run: () => { if (typeof openConvert === 'function') openConvert(); } },
    { id: 'devkit', title: 'Kit Desenvolvedor', label: 'DevKit', view: 'devkit', color: '#4b85f8',
      icon: () => SVG('<path d="M8 7l-5 5 5 5M16 7l5 5-5 5M14 4l-4 16" fill="none" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>'),
      active: () => isServiceOn('devkit'),
      run: () => (typeof window.openDevkitView === 'function' ? window.openDevkitView() : api.devkitOpen && api.devkitOpen()) },
    { id: 'devices', title: 'Bluetooth e Dispositivos', label: 'Dispositivos', color: '#64d2ff',
      icon: () => SVG('<path d="m7 7 10 10-5 5V2l5 5L7 17" fill="none" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>'),
      active: () => isServiceOn('devices'),
      run: () => panelOff(() => api.devCmd && api.devCmd('show')) },
    { id: 'phone', title: 'Gerenciar Arquivos Celular', label: 'Celular', color: '#3ddc84',
      icon: () => SVG('<rect x="6.5" y="2.5" width="11" height="19" rx="2.5" fill="none" stroke-width="2"/><path d="M10.5 18h3" fill="none" stroke-width="2" stroke-linecap="round"/>'),
      active: () => isServiceOn('phone'),
      run: () => panelOff(() => api.phoneOpen && api.phoneOpen()) },
    { id: 'kvm', title: 'Compartilhamento de Teclado e Mouse', label: 'Mouse', color: '#4b85f8',
      icon: () => SVG('<path d="M6 3l12 8-5.2 1.2L15.5 18l-2.3 1-2.7-5.7L6 17z" fill="none" stroke-width="2" stroke-linejoin="round"/>'),
      active: () => isServiceOn('kvm'),
      run: () => panelOff(() => api.kvmOpen && api.kvmOpen()) },
  ];

  const SVC_BY_ID = Object.fromEntries(QUICK_SERVICES.map((s) => [s.id, s]));
  let quickTabs = [...DEFAULT_QUICK_TABS];

  function normalizeQuickTabs(arr) {
    if (!Array.isArray(arr) || arr.length !== 6) return [...DEFAULT_QUICK_TABS];
    const seen = new Set();
    const out = [];
    for (const raw of arr) {
      const id = String(raw || '').trim();
      if (!id) { out.push(''); continue; }
      if (!SVC_BY_ID[id] || seen.has(id)) return [...DEFAULT_QUICK_TABS];
      seen.add(id);
      out.push(id);
    }
    return out;
  }

  // key ('T'..'P') assigned to a service id (or '' if not in quickTabs)
  window.quickKeyForService = (svcId) => {
    const id = svcId === 'markdown' ? 'markitdown' : svcId === 'sounds' ? 'ambient' : svcId;
    const idx = quickTabs.indexOf(id);
    return idx >= 0 ? QUICK_KEYS[idx] : '';
  };

  window.getQuickTabs = () => [...quickTabs];

  window.quickTabSummary = () => {
    const names = quickTabs.map((id, i) => (id && SVC_BY_ID[id] ? `${QUICK_KEYS[i]}: ${SVC_BY_ID[id].label || SVC_BY_ID[id].title}` : `${QUICK_KEYS[i]}: —`));
    return names.join(' · ');
  };

  // execute the quick tab at key letter ('t'..'p') in keyboard mode
  window.runQuickTabKey = (keyLower) => {
    const idx = QUICK_KEYS.indexOf(String(keyLower || '').toUpperCase());
    if (idx < 0) return false;
    const id = quickTabs[idx];
    const svc = id && SVC_BY_ID[id];
    if (!svc || !svc.active()) return false;
    svc.run();
    return true;
  };

  function renderQuickTabsBar() {
    const nav = document.querySelector('nav.tabs');
    const appsTab = $('appsTab');
    if (!nav || !appsTab) return;
    nav.querySelectorAll('.tab[data-quick-slot]').forEach((el) => el.remove());

    quickTabs.forEach((id, idx) => {
      if (!id) return;
      const svc = SVC_BY_ID[id];
      if (!svc || !svc.active()) return;
      const btn = document.createElement('button');
      btn.className = `tab${svc.view && view === svc.view ? ' is-active' : ''}`;
      btn.dataset.quickSlot = String(idx);
      btn.dataset.quickService = id;
      if (svc.color) btn.style.setProperty('--tc', svc.color);
      if (svc.view) btn.dataset.goto = svc.view;
      if (id === 'whatsapp') btn.setAttribute('data-wa', '');
      if (id === 'markitdown') btn.dataset.open = 'markdown';
      btn.title = `${svc.title} (${QUICK_KEYS[idx]})`;
      btn.innerHTML = svc.icon();
      if (svc.label && !svc.iconOnly) {
        const sp = document.createElement('span');
        sp.textContent = svc.label;
        btn.append(sp);
      }
      const k = document.createElement('kbd');
      k.className = 'key';
      k.textContent = QUICK_KEYS[idx];
      btn.append(k);
      btn.addEventListener('click', (e) => {
        e.stopPropagation();
        if (typeof window.guardUnsavedCust === 'function' && window.guardUnsavedCust(() => svc.run())) return;
        svc.run();
      });
      nav.insertBefore(btn, appsTab);
    });
  }

  function makeIconSpan(svc, cls) {
    const span = document.createElement('span');
    span.className = cls;
    if (!svc) {
      span.innerHTML = SVG('<circle cx="12" cy="12" r="8.5" fill="none" stroke-width="1.8"/><path d="M8 16 16 8" fill="none" stroke-width="1.8"/>');
      return span;
    }
    if (svc.color) span.style.setProperty('--fc', svc.color);
    span.innerHTML = svc.icon();
    return span;
  }

  function renderQuickTabsSettings() {
    const box = $('quickTabsList');
    if (!box) return;
    box.replaceChildren(...QUICK_KEYS.map((key, idx) => {
      const wrap = document.createElement('div');
      wrap.className = 'qt-item';
      const row = document.createElement('div');
      row.className = 'set-row qt-row';
      const left = document.createElement('span');
      left.className = 'qt-left';
      const k = document.createElement('kbd');
      k.className = 'key';
      k.textContent = key;
      const txt = document.createElement('b');
      txt.textContent = `Posição ${idx + 1} (tecla ${key})`;
      left.append(k, txt);

      const right = document.createElement('div');
      right.className = 'qt-right';
      const cur = quickTabs[idx] || '';
      const svc = cur && SVC_BY_ID[cur];
      const field = document.createElement('div');
      field.className = `qt-field${svc ? '' : ' empty'}${svc && !isServiceOn(cur) ? ' off' : ''}`;
      field.dataset.qtSlot = String(idx);
      const label = document.createElement('span');
      label.textContent = svc ? svc.title + (!isServiceOn(cur) ? ' (desativado)' : '') : 'Vazio';
      field.append(makeIconSpan(svc, 'qt-field-ico'), label);

      const swapBtn = document.createElement('button');
      swapBtn.type = 'button';
      swapBtn.className = 'size-open qt-swap-btn';
      swapBtn.dataset.qtSwap = String(idx);
      swapBtn.textContent = 'Trocar';
      swapBtn.setAttribute('aria-label', `Trocar atalho ${key}`);
      swapBtn.addEventListener('click', (e) => {
        e.stopPropagation();
        openQuickTabPick(idx);
      });

      right.append(field, swapBtn);
      row.append(left, right);
      wrap.append(row);
      return wrap;
    }));
  }

  function chooseQuickTab(idx, chosen) {
    const next = [...quickTabs];
    if (chosen) {
      const otherIdx = next.indexOf(chosen);
      if (otherIdx !== -1 && otherIdx !== idx) next[otherIdx] = next[idx];
    }
    next[idx] = chosen;
    applyAndSaveQuickTabs(next);
  }

  const fold = (t) => t.normalize('NFD').replace(/[̀-ͯ]/g, '').toLowerCase();

  let pickingSlot = 0;
  let pickFocusedIdx = 0;

  window.quickTabPickTitle = () => `Trocar atalho ${QUICK_KEYS[pickingSlot] || 'T'}`;

  function visiblePickCards() {
    const grid = $('qtPickGrid');
    return grid ? [...grid.querySelectorAll('.qt-card:not([hidden])')] : [];
  }

  function highlightPickCard(nextIdx, focusCard = false) {
    const cards = visiblePickCards();
    const all = $('qtPickGrid') ? [...$('qtPickGrid').querySelectorAll('.qt-card')] : [];
    all.forEach((c) => c.classList.remove('is-focused'));
    if (!cards.length) { pickFocusedIdx = -1; return; }
    pickFocusedIdx = ((nextIdx % cards.length) + cards.length) % cards.length;
    const target = cards[pickFocusedIdx];
    target.classList.add('is-focused');
    target.scrollIntoView({ block: 'nearest' });
    if (focusCard) target.focus({ preventScroll: true });
  }

  function filterQuickTabCards() {
    const input = $('qtPickSearch');
    const q = fold((input ? input.value : '').trim());
    const grid = $('qtPickGrid');
    if (!grid) return;
    let shown = 0;
    grid.querySelectorAll('.qt-card').forEach((card) => {
      const match = !q || fold(card.dataset.qtSearch || '').includes(q);
      card.hidden = !match;
      if (match) shown++;
    });
    if ($('qtPickEmpty')) $('qtPickEmpty').hidden = shown > 0;
    highlightPickCard(0, false);
  }

  function renderQuickTabPickCards() {
    const grid = $('qtPickGrid');
    if (!grid) return;
    const sorted = [...QUICK_SERVICES].sort((a, b) => a.title.localeCompare(b.title, 'pt-BR'));
    const options = [{ id: '', title: 'Vazio', svc: null }, ...sorted.map((svc) => ({ id: svc.id, title: svc.title, svc }))];
    const currentId = quickTabs[pickingSlot] || '';
    grid.replaceChildren(...options.map((opt) => {
      const card = document.createElement('button');
      card.type = 'button';
      const isCurrent = currentId === opt.id;
      const where = opt.id ? quickTabs.indexOf(opt.id) : -1;
      const off = !!(opt.id && !isServiceOn(opt.id));
      card.className = `qt-card${isCurrent ? ' is-current' : ''}${off ? ' off' : ''}`;
      card.setAttribute('role', 'option');
      card.setAttribute('aria-selected', String(isCurrent));
      card.dataset.qtId = opt.id;
      card.dataset.qtSearch = opt.title;
      if (opt.svc && opt.svc.color) card.style.setProperty('--fc', opt.svc.color);

      const top = document.createElement('span');
      top.className = 'qt-card-top';
      top.append(makeIconSpan(opt.svc, 'qt-card-ico'));
      if (isCurrent) {
        const badge = document.createElement('span');
        badge.className = 'qt-card-badge';
        badge.textContent = 'Atual';
        top.append(badge);
      } else if (where !== -1 && where !== pickingSlot) {
        const badge = document.createElement('span');
        badge.className = 'qt-card-badge';
        badge.textContent = `Atalho ${QUICK_KEYS[where]}`;
        top.append(badge);
      } else if (off) {
        const badge = document.createElement('span');
        badge.className = 'qt-card-badge';
        badge.textContent = 'Desativado';
        top.append(badge);
      }

      const name = document.createElement('span');
      name.className = 'qt-card-name';
      name.textContent = opt.title;
      card.title = opt.title;
      card.append(top, name);
      card.addEventListener('click', (e) => {
        e.stopPropagation();
        chooseQuickTab(pickingSlot, opt.id);
        closeQuickTabPick();
      });
      card.addEventListener('focus', () => {
        const idxInVisible = visiblePickCards().indexOf(card);
        if (idxInVisible >= 0) highlightPickCard(idxInVisible, false);
      });
      return card;
    }));
    filterQuickTabCards();
  }

  function openQuickTabPick(idx) {
    pickingSlot = idx;
    const input = $('qtPickSearch');
    if (input) input.value = '';
    renderQuickTabPickCards();
    pinned = true;
    setView('quicktab-pick');
    if (!expanded) setExpanded(true);
    if (api.focus) api.focus(true);
    const focusSearch = () => {
      if (input && view === 'quicktab-pick') input.focus({ preventScroll: true });
    };
    requestAnimationFrame(focusSearch);
    setTimeout(focusSearch, 60);
  }
  window.openQuickTabPick = openQuickTabPick;

  function closeQuickTabPick() {
    setView('settings');
    if (typeof window.openSettingsSub === 'function') window.openSettingsSub('quicktabs');
  }
  window.closeQuickTabPick = closeQuickTabPick;

  if ($('qtPickBack')) {
    $('qtPickBack').addEventListener('click', (e) => {
      e.stopPropagation();
      closeQuickTabPick();
    });
  }
  if ($('qtPickSearch')) {
    const search = $('qtPickSearch');
    search.addEventListener('input', filterQuickTabCards);
    search.addEventListener('pointerdown', () => { if (api.focus) api.focus(true); });
    search.addEventListener('keydown', (e) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        closeQuickTabPick();
        return;
      }
      if (e.key === 'Enter') {
        e.preventDefault();
        e.stopPropagation();
        const cards = visiblePickCards();
        const target = cards[pickFocusedIdx >= 0 ? pickFocusedIdx : 0];
        if (target) target.click();
        return;
      }
      if (['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown'].includes(e.key)) {
        e.preventDefault();
        e.stopPropagation();
        const cards = visiblePickCards();
        if (!cards.length) return;
        const cols = 4;
        const cur = pickFocusedIdx >= 0 ? pickFocusedIdx : 0;
        if (e.key === 'ArrowRight') highlightPickCard(cur + 1, false);
        else if (e.key === 'ArrowLeft') highlightPickCard(cur - 1, false);
        else if (e.key === 'ArrowDown') highlightPickCard(cur + cols < cards.length ? cur + cols : cur % cols, false);
        else if (e.key === 'ArrowUp') highlightPickCard(cur - cols >= 0 ? cur - cols : cur + cols * Math.floor((cards.length - 1 - cur) / cols), false);
      }
    });
  }
  document.addEventListener('keydown', (e) => {
    if (!expanded || view !== 'quicktab-pick') return;
    if (e.target === $('qtPickSearch')) return;
    const cards = visiblePickCards();
    if (!cards.length) return;
    const cols = 4;
    const cur = pickFocusedIdx >= 0 ? pickFocusedIdx : 0;
    if (e.key === 'ArrowRight') { e.preventDefault(); highlightPickCard(cur + 1, true); }
    else if (e.key === 'ArrowLeft') { e.preventDefault(); highlightPickCard(cur - 1, true); }
    else if (e.key === 'ArrowDown') { e.preventDefault(); highlightPickCard(cur + cols < cards.length ? cur + cols : cur % cols, true); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); highlightPickCard(cur - cols >= 0 ? cur - cols : cur + cols * Math.floor((cards.length - 1 - cur) / cols), true); }
    else if (e.key === 'Enter' && !(e.target && e.target.closest && e.target.closest('button.qt-card'))) {
      e.preventDefault();
      if (cards[cur]) cards[cur].click();
    }
  });

  function renderQuickTabsShortcutDocs() {
    const box = $('keysQuickTabsDynamic');
    if (!box) return;
    const rows = [];
    // R -> Início (always fixed)
    const rRow = document.createElement('div');
    rRow.className = 'key-row';
    const rCombo = document.createElement('span');
    rCombo.className = 'key-combo';
    const rKbd = document.createElement('kbd');
    rKbd.className = 'key';
    rKbd.textContent = 'R';
    rCombo.append(rKbd);
    const rText = document.createElement('span');
    rText.textContent = 'Início';
    rRow.append(rCombo, rText);
    rows.push(rRow);

    quickTabs.forEach((id, idx) => {
      if (!id) return;
      const svc = SVC_BY_ID[id];
      if (!svc || !svc.active()) return;
      const row = document.createElement('div');
      row.className = 'key-row';
      const combo = document.createElement('span');
      combo.className = 'key-combo';
      const k = document.createElement('kbd');
      k.className = 'key';
      k.textContent = QUICK_KEYS[idx];
      combo.append(k);
      const text = document.createElement('span');
      text.textContent = svc.title;
      row.append(combo, text);
      rows.push(row);
    });

    const escRow = document.createElement('div');
    escRow.className = 'key-row';
    const escCombo = document.createElement('span');
    escCombo.className = 'key-combo';
    const escKbd = document.createElement('kbd');
    escKbd.className = 'key';
    escKbd.textContent = 'Esc';
    escCombo.append(escKbd);
    const escText = document.createElement('span');
    escText.textContent = 'Volta ao Início; no Início, fecha o painel';
    escRow.append(escCombo, escText);
    rows.push(escRow);

    box.replaceChildren(...rows);
  }

  function refreshAllQuickTabs() {
    renderQuickTabsBar();
    renderQuickTabsSettings();
    renderQuickTabsShortcutDocs();
    if (typeof window.renderSettingsCards === 'function') window.renderSettingsCards();
    if (typeof window.invalidateFullMenu === 'function' && typeof window.applyMode === 'function') {
      window.invalidateFullMenu();
      window.applyMode();
    }
  }
  window.refreshQuickTabs = refreshAllQuickTabs;

  function applyAndSaveQuickTabs(next) {
    quickTabs = normalizeQuickTabs(next);
    refreshAllQuickTabs();
    if (api.setQuickTabs) api.setQuickTabs(quickTabs);
  }

  if ($('quickTabsReset')) {
    $('quickTabsReset').addEventListener('click', (e) => {
      e.preventDefault();
      applyAndSaveQuickTabs([...DEFAULT_QUICK_TABS]);
    });
  }

  api.onSettings((s) => {
    if (s && Array.isArray(s.quickTabs)) {
      quickTabs = normalizeQuickTabs(s.quickTabs);
    }
    refreshAllQuickTabs();
  });

  new MutationObserver(() => renderQuickTabsBar()).observe(island, { attributes: true, attributeFilter: ['data-view'] });
  refreshAllQuickTabs();
})();
