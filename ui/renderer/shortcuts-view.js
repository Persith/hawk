/* Hawk panel (src/renderer): the global keyboard shortcuts on the Atalhos screen, and changing them
   (src-tauri/src/shortcuts.rs). "Editar atalhos" turns each shortcut into a button: click it, press the new
   combination (Ctrl, Alt or Win + a key; Esc cancels). Hawk refuses one that another active function already has, or
   that another program holds; if it belongs to a disabled service, an in-panel modal offers to swap them atomically. */

const SHORTCUT_TEXT = {
  toggle: ['Abre e fecha o painel', 'Se algo espera por você, vai direto: o Claude pedindo permissão, a conversa do WhatsApp com a sugestão ou a resposta do Claude que terminou'],
  prev: ['Música: volta', 'O notch cresce um instante mostrando a música'],
  play: ['Música: pausa ou toca', 'O notch cresce um instante mostrando a música'],
  next: ['Música: passa', 'O notch cresce um instante mostrando a música'],
  voldown: ['Abaixa o volume da música', 'De 5 em 5%, só no app que está tocando; o notch mostra a barra do volume'],
  volup: ['Aumenta o volume da música', 'De 5 em 5%, só no app que está tocando; o notch mostra a barra do volume'],
  mic: ['Muta e desmuta o microfone', 'Enquanto estiver mudo, o ícone do microfone cortado fica no notch e no topo do painel'],
  bt: ['Dispositivos conectados', 'Bluetooth e dongles, cada um com a bateria; apertar de novo fecha'],
  timer: ['Temporizador', 'Arraste horas, minutos e segundos e aperte Iniciar (Enter); a contagem fica no notch, em azul, e ao terminar os olhos ficam amarelos até você abrir o Hawk. Abre dentro do painel; Esc fecha'],
  picker: ['Coletor de Cor', 'Congela a tela, os olhos pegam a cor sob o mouse e uma lupa acompanha o cursor; roda para frente aproxima, para trás afasta; clique pega a cor; Esc ou clique nos olhos cancela'],
  notes: ['Nova nota', 'Abre a janela para criar um Lembrete ou um A Fazer, que vai para a borda direita da tela; até 4 notas ao mesmo tempo'],
  colors: ['Lista de cores', 'As últimas 8 cores pegas, a mais nova em cima, com botão de copiar o HEX (sem o #) de novo; fecha ao apertar de novo, 2,5 s depois de copiar ou ao clicar em outra janela'],
  ocr: ['Coletor de texto', 'Congela a tela: clique e arraste sobre o texto e solte; ele já vai para a área de transferência (Ctrl+V cola). Botão direito segurando o esquerdo refaz a seleção; Esc sai'],
  shot: ['Captura de Tela', 'Congela a tela: arraste sobre a área e solte; abre uma janela para desenhar, pôr setas e textos, e copiar ou salvar a imagem. Botão direito segurando o esquerdo refaz a seleção; Esc sai'],
  texts: ['Lista de textos', 'Os últimos 6 textos coletados, o mais novo em cima: ver o texto completo ou copiar de novo; fecha ao apertar de novo, 2,5 s depois de copiar ou ao clicar em outra janela'],
};
const SERVICE_OF_ACTION = {
  toggle: 'geral',
  prev: 'music', play: 'music', next: 'music', voldown: 'music', volup: 'music',
  mic: 'devices', bt: 'devices',
  timer: 'timer',
  picker: 'picker', colors: 'picker',
  ocr: 'ocr', texts: 'ocr',
  shot: 'shot',
  notes: 'notes',
};
// the global shortcuts, one card per service (several shortcuts of one service share a card); any other: its own
const SHORTCUT_GROUPS = [['toggle'], ['prev', 'play', 'next', 'voldown', 'volup'], ['mic', 'bt'], ['timer'],
  ['picker', 'colors'], ['ocr', 'texts'], ['shot'], ['notes']];

let shortcutList = [];
let editingKeys = false;
let recording = null; // the action waiting for its new combination
let pendingSwap = null; // { action, accel } when a recorded combo belongs to a disabled service

const kbd = (text) => { const k = document.createElement('kbd'); k.className = 'key'; k.textContent = text; return k; };
function shortcutLabel(id) { return (shortcutList.find((s) => s.id === id) || {}).label || ''; }

function keysMsg(text, error) {
  const el = $('keysMsg');
  el.hidden = !text;
  el.textContent = text || '';
  el.classList.toggle('error', !!error);
}

function closeSwapModal() {
  pendingSwap = null;
  if ($('keysSwapModal')) $('keysSwapModal').hidden = true;
}

function openSwapModal(action, accel, conflict) {
  pendingSwap = { action, accel };
  const modal = $('keysSwapModal');
  if (!modal) return;
  $('keysSwapText').textContent = `${conflict.label} já é o atalho de ${conflict.serviceName} (desativado). Trocar?`;
  modal.hidden = false;
  if ($('keysSwapConfirm')) $('keysSwapConfirm').focus({ preventScroll: true });
}

if ($('keysSwapCancel')) {
  $('keysSwapCancel').addEventListener('click', (e) => {
    e.stopPropagation();
    closeSwapModal();
    keysMsg('');
  });
}
if ($('keysSwapConfirm')) {
  $('keysSwapConfirm').addEventListener('click', async (e) => {
    e.stopPropagation();
    if (!pendingSwap) return;
    const { action, accel } = pendingSwap;
    closeSwapModal();
    const r = await (api.swapShortcut ? api.swapShortcut(action, accel) : api.setShortcut(action, accel));
    applyShortcuts(r);
    keysMsg(r && r.ok ? 'Atalho trocado.' : (r && r.error) || 'Não deu para trocar esse atalho.', !(r && r.ok));
  });
}

function actionServiceOn(s) {
  const svc = s.serviceId || SERVICE_OF_ACTION[s.id] || 'geral';
  if (svc === 'geral') return true;
  return typeof isServiceOn !== 'function' || isServiceOn(svc);
}

function renderShortcuts() {
  const box = $('keysGlobal');
  if (!box) return;
  const rowOf = (s) => {
    const [title, sub] = SHORTCUT_TEXT[s.id] || [s.id, ''];
    const row = document.createElement('div');
    row.className = 'key-row';
    row.dataset.action = s.id;
    const combo = document.createElement('span');
    combo.className = 'key-combo';
    if (editingKeys) {
      const b = document.createElement('button');
      b.className = `key-edit${recording === s.id ? ' rec' : ''}`;
      b.textContent = recording === s.id ? 'Aperte o atalho…' : s.label;
      b.title = 'Clique e aperte a nova combinação (Esc cancela)';
      b.addEventListener('click', (e) => { e.stopPropagation(); startRecording(s.id); });
      combo.append(b);
      if (!s.isDefault) {
        const r = document.createElement('button');
        r.className = 'key-undo';
        r.title = 'Voltar ao padrão';
        r.textContent = '↺';
        r.addEventListener('click', async (e) => { e.stopPropagation(); applyShortcuts(await api.resetShortcut(s.id)); keysMsg(''); });
        combo.append(r);
      }
    } else {
      combo.append(kbd(s.label));
    }
    const text = document.createElement('span');
    text.textContent = title;
    const small = document.createElement('small');
    small.textContent = s.off ? `Desligado na subtela do serviço · ${sub}` : s.ok ? sub : 'Outro programa já usa essa combinação: escolha outra em Editar atalhos.';
    if (!s.ok || s.off) small.classList.add('key-warn');
    text.append(small);
    row.append(combo, text);
    return row;
  };
  const activeList = shortcutList.filter(actionServiceOn);
  const grouped = new Set(SHORTCUT_GROUPS.flat());
  const groups = SHORTCUT_GROUPS.map((ids) => ids.map((id) => activeList.find((s) => s.id === id)).filter(Boolean))
    .concat(activeList.filter((s) => !grouped.has(s.id)).map((s) => [s]))
    .filter((g) => g.length);
  box.replaceChildren(...groups.map((g) => {
    const card = document.createElement('section');
    card.className = 'set-group';
    const svc = g[0].serviceId || SERVICE_OF_ACTION[g[0].id] || 'geral';
    card.dataset.serviceGroup = svc;
    card.append(...g.map(rowOf));
    return card;
  }));

  // filter static panel shortcut cards/rows by active services
  document.querySelectorAll('#keysList [data-key-service]').forEach((el) => {
    const svcs = (el.dataset.keyService || '').split(',').map((x) => x.trim()).filter(Boolean);
    const anyOn = !svcs.length || svcs.some((id) => typeof isServiceOn !== 'function' || isServiceOn(id));
    el.hidden = !anyOn;
  });

  $('keysEdit').textContent = editingKeys ? 'Concluir' : 'Editar atalhos';
  $('keysReset').hidden = !editingKeys;
  renderShortcutHints();
  if (typeof renderServiceShortcutHints === 'function') renderServiceShortcutHints();
  if (typeof renderSettingsCards === 'function') renderSettingsCards();
  if (view === 'keys') fitPanel();
}

window.openShortcutsFor = (serviceId) => {
  if (typeof window.enterKeys === 'function') {
    window.enterKeys({
      view: 'settings',
      settingsSub: typeof window.getSettingsSub === 'function' ? window.getSettingsSub() : null,
      fmTemp: false,
    });
  } else {
    pinned = true;
    setView('keys');
  }
  if (!expanded) setExpanded(true);
  const scrollAndHighlight = () => {
    const list = $('keysList');
    const card = document.querySelector(`#keysGlobal .set-group[data-service-group="${serviceId}"]`);
    if (!list || !card) return;
    document.querySelectorAll('#keysGlobal .set-group.hl').forEach((c) => c.classList.remove('hl'));
    card.classList.add('hl');
    const r = card.getBoundingClientRect();
    const box = list.getBoundingClientRect();
    list.scrollTo({ top: Math.max(0, list.scrollTop + (r.top - box.top) - 24), behavior: 'smooth' });
    setTimeout(() => card.classList.remove('hl'), 2200);
  };
  requestAnimationFrame(scrollAndHighlight);
  setTimeout(scrollAndHighlight, 350);
};

// "Ctrl+Alt+J", "Ctrl+Alt+K"... -> [Ctrl+Alt] + [J] volta [K] pausa, when they share the modifiers
function hintLine(el, items) {
  if (!el) return;
  const labels = items.map(([id]) => shortcutLabel(id));
  if (labels.some((l) => !l)) return;
  const prefix = (l) => l.slice(0, l.lastIndexOf('+'));
  const same = labels.every((l) => l.includes('+') && prefix(l) === prefix(labels[0]));
  const parts = [];
  if (same) parts.push(kbd(prefix(labels[0])), '+');
  items.forEach(([, word], i) => parts.push(kbd(same ? labels[i].slice(labels[i].lastIndexOf('+') + 1) : labels[i]), word));
  el.replaceChildren(...parts);
}
function renderShortcutHints() {
  hintLine($('mdKeysMusic'), [['prev', 'volta'], ['play', 'pausa'], ['next', 'passa']]);
  hintLine($('mdKeysVol'), [['voldown', 'vol −'], ['volup', 'vol +']]);
  const head = $('keysToggleHead');
  if (head && shortcutLabel('toggle')) head.textContent = `Com o painel aberto pelo ${shortcutLabel('toggle')}`;
  renderHint(); // bottom right: [Ctrl+Alt+H] Abre e Fecha (core.js)
}

function applyShortcuts(r) {
  if (Array.isArray(r)) shortcutList = r;
  else if (r && Array.isArray(r.list)) shortcutList = r.list;
  renderShortcuts();
}

// ---------------------------------------------------------------- recording a new combination
const MOD_KEYS = ['Control', 'Alt', 'Shift', 'Meta', 'AltGraph', 'OS'];
// the key's code (KeyT, Digit1, Comma...); some keyboards / remote tools send none: worked out from keyCode
const KEYCODE_NAMES = { 32: 'Space', 186: 'Semicolon', 187: 'Equal', 188: 'Comma', 189: 'Minus', 190: 'Period', 191: 'Slash',
  192: 'Backquote', 219: 'BracketLeft', 220: 'Backslash', 221: 'BracketRight', 222: 'Quote', 37: 'ArrowLeft', 38: 'ArrowUp',
  39: 'ArrowRight', 40: 'ArrowDown', 36: 'Home', 35: 'End', 33: 'PageUp', 34: 'PageDown', 45: 'Insert', 46: 'Delete' };
function codeOf(e) {
  if (e.code) return e.code;
  const k = e.keyCode;
  if (k >= 65 && k <= 90) return `Key${String.fromCharCode(k)}`;
  if (k >= 48 && k <= 57) return `Digit${k - 48}`;
  if (k >= 96 && k <= 105) return `Numpad${k - 96}`;
  if (k >= 112 && k <= 123) return `F${k - 111}`;
  return KEYCODE_NAMES[k] || '';
}
async function startRecording(id) {
  closeSwapModal();
  if (recording) await stopRecording();
  recording = id;
  keysMsg('Aperte a nova combinação: Ctrl, Alt ou Win junto com uma tecla. Esc cancela.');
  await api.pauseShortcuts(true); // every shortcut off, so pressing an existing one records it
  api.focus(true);
  renderShortcuts();
}
async function stopRecording() {
  recording = null;
  await api.pauseShortcuts(false);
  renderShortcuts();
}
window.addEventListener('keydown', async (e) => {
  if (pendingSwap && e.key === 'Escape') {
    e.preventDefault();
    e.stopImmediatePropagation();
    closeSwapModal();
    keysMsg('');
    return;
  }
  if (!recording) return;
  e.preventDefault();
  e.stopImmediatePropagation(); // not the panel's keys (Esc, R / T / Y...)
  if (e.key === 'Escape') { keysMsg(''); await stopRecording(); return; }
  if (MOD_KEYS.includes(e.key)) return; // wait for the key itself
  const mods = [];
  if (e.ctrlKey) mods.push('Control');
  if (e.altKey) mods.push('Alt');
  if (e.shiftKey) mods.push('Shift');
  if (e.metaKey) mods.push('Super');
  if (!e.ctrlKey && !e.altKey && !e.metaKey) { keysMsg('Use Ctrl, Alt ou Win junto com a tecla.', true); return; }
  const code = codeOf(e);
  if (!code) { keysMsg('Essa tecla não pode ser usada. Tente outra.', true); return; }
  const id = recording;
  recording = null;
  const accel = [...mods, code].join('+');
  const r = await api.setShortcut(id, accel);
  applyShortcuts(r);
  await api.pauseShortcuts(false);
  if (r && r.conflictDisabled) {
    keysMsg('');
    openSwapModal(id, accel, r.conflictDisabled);
  } else {
    keysMsg(r && r.ok ? 'Atalho salvo.' : (r && r.error) || 'Não deu para salvar esse atalho.', !(r && r.ok));
  }
  renderShortcuts();
}, true);

$('keysEdit').addEventListener('click', async () => {
  closeSwapModal();
  editingKeys = !editingKeys;
  if (!editingKeys && recording) await stopRecording();
  keysMsg(editingKeys ? 'Clique num atalho e aperte a nova combinação.' : '');
  renderShortcuts();
});
$('keysReset').addEventListener('click', async () => {
  closeSwapModal();
  if (recording) await stopRecording();
  applyShortcuts(await api.resetShortcut(''));
  keysMsg('Todos os atalhos voltaram ao padrão.');
});

// leaving the Atalhos screen (or the panel closing) ends the editing: the shortcuts never stay off
new MutationObserver(() => {
  if (view === 'keys' && expanded) return;
  closeSwapModal();
  if (recording) stopRecording();
  if (editingKeys) { editingKeys = false; keysMsg(''); renderShortcuts(); }
}).observe(island, { attributes: true, attributeFilter: ['class', 'data-view'] });

if (api.onShortcuts) api.onShortcuts(applyShortcuts);
if (api.shortcuts) api.shortcuts().then(applyShortcuts).catch(() => {});
