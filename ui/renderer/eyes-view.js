/* Hawk panel (src/renderer): Ajustes → Aparência → "Alterar estilo dos olhos do Hawk".
   The styles are in eyes/ (from kit-olhos; eyes/eyes-core.js puts the chosen one on the notch and on the
   panel's previews). Alterar opens a screen with the notch at its real size and every style as a radio below:
   picking one shows it there at once; Aplicar saves it (settings.json "eyeTheme"), Cancelar / Esc /
   leaving the screen goes back to the saved one. */
(() => {
  if (!window.HawkEyes) return;
  const pv = $('eyesPreview');

  let saved = 'padrao'; // what settings.json says
  let draft = null; // the style being tried on this screen (null: not on it)

  // the previews show the style too: Tamanho, Personalizar and this screen
  [$('sizePreview'), $('custPreview'), pv].forEach((box) => box && HawkEyes.mirror(box));
  HawkEyes.setTheme('padrao');

  const nameOf = (id) => (HawkEyes.list().find((t) => t.id === id) || { name: 'Padrão' }).name;

  function renderList() {
    // Padrão first, the others in alphabetical order of their names
    const cur = draft !== null ? draft : saved;
    const list = HawkEyes.list().sort((a, b) => (a.id === 'padrao' ? -1 : b.id === 'padrao' ? 1 : a.name.localeCompare(b.name, 'pt-BR')));
    $('eyesList').replaceChildren(...list.map((t) => {
      const row = document.createElement('label');
      row.className = 'eyes-opt';
      const input = document.createElement('input');
      input.type = 'radio';
      input.name = 'eyeStyle';
      input.value = t.id;
      input.checked = t.id === cur;
      input.addEventListener('change', () => { if (input.checked) choose(t.id); });
      const dot = document.createElement('i');
      const name = document.createElement('span');
      name.textContent = t.name;
      row.append(input, dot, name);
      return row;
    }));
  }

  function choose(id) {
    draft = id;
    HawkEyes.setTheme(id); // the notch is hidden while the panel is open: only the preview shows it
  }

  function openEyes() {
    draft = saved;
    // the preview: the notch's real size (Ajustes → Tamanho)
    const w = (typeof sizes !== 'undefined' && sizes.notchW) || 168;
    const h = (typeof sizes !== 'undefined' && sizes.notchH) || 34;
    pv.style.setProperty('--pw', `${w}px`);
    pv.style.setProperty('--ph', `${h}px`);
    pv.parentElement.style.setProperty('--stage-ph', `${h}px`);
    pv.classList.toggle('light', document.body.classList.contains('light-notch'));
    renderList();
    setView('eyes');
    requestAnimationFrame(() => { const on = $('eyesList').querySelector('input:checked'); if (on) on.focus({ preventScroll: true }); });
  }

  // back to the saved style (Cancelar, Esc, another screen, the panel closed)
  function dropDraft() {
    if (draft === null) return;
    draft = null;
    HawkEyes.setTheme(saved);
  }

  function saveDraft() {
    const id = draft || saved;
    draft = null;
    saved = id;
    $('eyesNow').textContent = nameOf(id);
    api.setEyeTheme(id);
  }

  window.isEyesCustDirty = () => view === 'eyes' && draft !== null && draft !== saved;
  // the unapplied-changes warning calls this from any screen: the style being tried here is saved
  window.saveEyesCustDraft = () => { if (draft !== null) saveDraft(); };
  window.discardEyesCustDraft = dropDraft;
  $('eyesOpen').addEventListener('click', openEyes);
  $('eyesCancel').addEventListener('click', () => { dropDraft(); setView('settings'); });
  $('eyesApply').addEventListener('click', () => { saveDraft(); setView('settings'); });

  // left this screen without Aplicar (or the panel closed): the saved style again
  new MutationObserver(() => {
    if (draft !== null && (island.dataset.view !== 'eyes' || !island.classList.contains('expanded'))) dropDraft();
  }).observe(island, { attributes: true, attributeFilter: ['data-view', 'class'] });

  api.onSettings((s) => {
    const id = s.eyeTheme && HawkEyes.has(s.eyeTheme) ? s.eyeTheme : 'padrao';
    saved = id;
    $('eyesNow').textContent = nameOf(id);
    if (draft === null) HawkEyes.setTheme(id);
  });
})();
