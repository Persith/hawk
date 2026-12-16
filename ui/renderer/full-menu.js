/* Hawk panel (src/renderer): "Ativar modo completo do menu no Hawk" (Ajustes > Sistema, setting fullMenu).
   On: the Início screen leaves the featured cards (home.js) and shows every screen and function of Hawk as a
   card, two per row, in three sections:
     APPS E CONTEXTO ATIVO     Claude Code, Antigravity, Música, WhatsApp: the panel key on the right (T Y U I)
                               and, under it, what is going on (session state, song playing, messages)
     CAPTURA E UTILITÁRIOS     Coletor de Cor / texto and their lists, MarkItDown, Temporizador, Dispositivos,
                               Microfone: the global shortcut as a key on the right, a clean description below
     SISTEMA E AJUSTES         Atalhos, Ajustes, Personalizar, Tamanho (a bit more compact)
   The panel grows to show them all (core.js: Início becomes a "tall" screen), scrolling inside only if the
   screen is too short. Its final height is worked out BEFORE the panel opens (tallOpenHeight, below): the
   window takes that size first, so the panel never opens cut and then jumps.
   A click opens the screen, or does what the function's shortcut does (the panel closes first for those that
   work on the screen or in a window of their own). Functions turned off in Ajustes, and cards turned off
   (Claude, Antigravity, WhatsApp), are not shown.
   Off (the compact mode, the default), Início shows the featured cards, and the full menu appears only for
   the current opening: while something is typed in "Buscar" (it searches every card, not just the featured
   ones; empty again, the featured cards come back), or after the "Apps" tab (key G). Closing the panel ends
   both: it opens compact again. The setting itself is never changed by them. */

let fullMenu = false; // the setting: always open in the full menu
let fmTemp = false;   // "Apps" (G), for this opening only
const fmOn = () => fullMenu || fmTemp || fmQuery.trim() !== '';
let compactW = '744px'; // the compact panel's width (music.js: it grows with the featured cards shown)
const fmFlags = { colorPicker: true, textGrab: true };
window.fmFlags = fmFlags;
window.isFmTemp = () => fmTemp;
window.setFmTemp = (on) => { fmTemp = !!on; applyMode(); };

const FM_SVG = (body) => `<svg viewBox="0 0 24 24" aria-hidden="true">${body}</svg>`;
const keyOf = (id, fallback) => (typeof shortcutLabel === 'function' && shortcutLabel(id)) || fallback;
const panelOff = (fn) => { setExpanded(false); setTimeout(fn, 450); }; // the notch's own messages need it closed
const hasClass = (c) => document.body.classList.contains(c);
const textOf = (id) => { const el = document.getElementById(id); return el ? el.textContent.trim() : ''; };
const safe = (fn, fallback) => { try { return fn(); } catch { return fallback; } };

// the live state of the four apps, for the indicator under their key: [kind, label]
const STATE_LABEL = { attention: 'Pedindo você', working: 'Trabalhando', done: 'Concluído', seen: 'Concluído' };
function appState(src) {
  const st = safe(() => src.aggregate(), 'idle');
  return [STATE_LABEL[st] ? st : 'idle', STATE_LABEL[st] || 'Sem sessão ativa'];
}

const FM_SECTIONS = [
  { title: 'Apps e contexto ativo', kind: 'apps', cards: [
    { id: 'claude', title: 'Claude Code', color: '#e8743b', img: 'icons/claude.svg', key: 'T',
      sub: () => `${textOf('claudeBig')} ${textOf('claudeSub')}`.trim() || 'Sessões, pedidos e respostas',
      status: () => { const [k, l] = appState(claude); return { kind: k, label: l }; },
      show: () => !hasClass('no-claude'), run: () => setView('claude') },
    { id: 'antigravity', title: 'Antigravity', color: '#4b85f8', img: 'icons/antigravity-tab.svg', key: 'Y',
      sub: () => `${textOf('agBig')} ${textOf('agSub')}`.trim() || 'Tarefas do Antigravity',
      status: () => { const [k, l] = appState(ag); return { kind: k, label: l }; },
      show: () => !hasClass('no-ag'), run: () => setView('antigravity') },
    { id: 'chatgpt', title: 'GPT Codex', color: '#10a37f', img: 'icons/chatgpt.svg',
      sub: () => `${textOf('gptBig')} ${textOf('gptSub')}`.trim() || 'Acompanha o Codex e o app ChatGPT',
      status: () => { const [k, l] = appState(gpt); return { kind: k, label: l === 'Sem sessão ativa' ? 'Parado' : l }; },
      show: () => !hasClass('no-gpt'), run: () => setView('codex') },
    { id: 'music', title: 'Música', color: '#3d63dd', key: 'U',
      icon: '<path d="M9 18V5l12-2v13" fill="none" stroke-width="2"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/>',
      sub: () => (media && media.present && media.title ? [media.title, media.artist].filter(Boolean).join(' · ') : 'Nada tocando'),
      status: () => (media && media.present && media.playing ? { kind: 'eq', label: 'Tocando' }
        : { kind: 'idle', label: media && media.present ? 'Pausada' : 'Parada' }),
      run: () => setView('music') },
    { id: 'whatsapp', title: 'WhatsApp', color: '#1daa61', wa: true, key: 'I',
      sub: () => textOf('waSub') || 'Conversas e mensagens',
      status: () => { const n = safe(() => waItems.length, 0); return n ? { kind: 'count', label: String(n) } : { kind: 'idle', label: 'Nenhuma nova' }; },
      show: () => !hasClass('no-wa'), run: () => api.openWhatsApp() },
  ] },
  { title: 'Captura e utilitários', kind: 'tools', cards: [
    { id: 'picker', title: 'Coletor de Cor', color: '#ff6b9a', shortcut: () => keyOf('picker', 'Ctrl+Alt+C'),
      icon: '<path d="m14.5 4.5 5 5M17 2l5 5-3 3-5-5z" fill="none" stroke-width="2" stroke-linejoin="round"/><path d="m14 7-9.5 9.5L3 21l4.5-1.5L17 10" fill="none" stroke-width="2" stroke-linejoin="round"/>',
      sub: () => 'Pega a cor de qualquer pixel da tela', show: () => fmFlags.colorPicker, run: () => panelOff(() => api.pickerToggle()) },
    { id: 'colors', title: 'Lista de cores', color: '#bf5af2', shortcut: () => keyOf('colors', 'Ctrl+Alt+V'),
      icon: '<circle cx="7" cy="7" r="3.2"/><circle cx="17" cy="7" r="3.2"/><circle cx="7" cy="17" r="3.2"/><circle cx="17" cy="17" r="3.2"/>',
      sub: () => 'As últimas cores coletadas', show: () => fmFlags.colorPicker,
      run: () => panelOff(async () => showColorList(await api.pickerList())) },
    { id: 'ocr', title: 'Coletor de texto', color: '#ffd60a', shortcut: () => keyOf('ocr', 'Ctrl+Alt+T'),
      icon: '<path d="M4 7V4h3M17 4h3v3M20 17v3h-3M7 20H4v-3" fill="none" stroke-width="2" stroke-linecap="round"/><path d="M8.5 9h7M12 9v7" fill="none" stroke-width="2.2" stroke-linecap="round"/>',
      sub: () => 'Copia o texto de qualquer parte da tela', show: () => fmFlags.textGrab, run: () => panelOff(() => api.ocrToggle()) },
    { id: 'texts', title: 'Lista de textos', color: '#ffb340', shortcut: () => keyOf('texts', 'Ctrl+Alt+Y'),
      icon: '<path d="M8 6h12M8 12h12M8 18h8" fill="none" stroke-width="2.2" stroke-linecap="round"/><circle cx="4" cy="6" r="1.4"/><circle cx="4" cy="12" r="1.4"/><circle cx="4" cy="18" r="1.4"/>',
      sub: () => 'Os últimos textos coletados', show: () => fmFlags.textGrab,
      run: () => panelOff(async () => showTextList(await api.ocrList())) },
    { id: 'shot', title: 'Captura de Tela', color: '#64d2ff', shortcut: () => keyOf('shot', 'Ctrl+Alt+S'),
      icon: '<path d="M4 8.5A1.5 1.5 0 0 1 5.5 7h2l1.5-2h6l1.5 2h2A1.5 1.5 0 0 1 20 8.5v9a1.5 1.5 0 0 1-1.5 1.5h-13A1.5 1.5 0 0 1 4 17.5z" fill="none" stroke-width="2" stroke-linejoin="round"/><circle cx="12" cy="13" r="3.4" fill="none" stroke-width="2"/>',
      sub: () => 'Recorta, anota, copia ou salva um print', run: () => panelOff(() => api.shotToggle()) },
    { id: 'markdown', title: 'MarkItDown', color: '#8b6cf6', tabIco: 'markdown',
      sub: () => 'Converte arquivos e vídeos em .md', run: () => openWindow('markdown') },
    { id: 'timer', title: 'Temporizador', color: '#ffc53d', tabIco: 'timer', shortcut: () => keyOf('timer', 'Ctrl+Alt+P'),
      sub: () => 'Contagem regressiva no notch', run: () => openTimerView() },
    { id: 'devices', title: 'Dispositivos', color: '#64d2ff', shortcut: () => keyOf('bt', 'Ctrl+Alt+B'),
      icon: '<path d="m7 7 10 10-5 5V2l5 5L7 17" fill="none" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>',
      sub: () => 'Bluetooth, dongles e bateria', run: () => panelOff(() => api.devCmd('show')) },
    { id: 'mic', title: 'Microfone', color: '#ff453a', shortcut: () => keyOf('mic', 'Ctrl+Alt+M'),
      icon: '<rect x="9" y="2" width="6" height="12" rx="3"/><path d="M5 11a7 7 0 0 0 14 0M12 18v4" fill="none" stroke-width="2" stroke-linecap="round"/>',
      sub: () => (island.classList.contains('mic-muted') ? 'Mudo: clique para ligar' : 'Ligado: clique para mutar'),
      run: () => { api.devCmd('mic'); setTimeout(refreshFullMenu, 300); } },
    { id: 'convert', title: 'Converter arquivo', color: '#30d158',
      icon: '<path d="M4 7h11M11 3l4 4-4 4M20 17H9M13 13l-4 4 4 4" fill="none" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>',
      sub: () => 'Solte ou escolha um arquivo: imagem, vídeo, áudio, PDF e mais', show: () => typeof convEnabled === 'function' && convEnabled(),
      run: () => openConvert() },
    { id: 'devkit', title: 'Kit Desenvolvedor', color: '#4b85f8',
      icon: '<path d="M8 7l-5 5 5 5M16 7l5 5-5 5M14 4l-4 16" fill="none" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>',
      sub: () => 'Gera CPF, CNPJ, placa, SUS e cartão de teste; conta e compara textos', run: () => (typeof window.openDevkitView === 'function' ? window.openDevkitView() : api.devkitOpen()) },
    { id: 'phone', title: 'Gerenciar Arquivos Celular', color: '#3ddc84',
      icon: '<rect x="6.5" y="2.5" width="11" height="19" rx="2.5" fill="none" stroke-width="2"/><path d="M10.5 18h3" fill="none" stroke-width="2" stroke-linecap="round"/>',
      sub: () => 'Fotos, Vídeos e Arquivos', run: () => panelOff(() => api.phoneOpen()) },
    { id: 'kvm', title: 'Compartilhamento de Teclado e Mouse', color: '#4b85f8',
      icon: '<path d="M6 3l12 8-5.2 1.2L15.5 18l-2.3 1-2.7-5.7L6 17z" fill="none" stroke-width="2" stroke-linejoin="round"/>',
      sub: () => '', run: () => panelOff(() => api.kvmOpen()) }, // title only, no description
    { id: 'notes', title: 'Notas e A Fazer', color: '#D8B006', shortcut: () => keyOf('notes', 'Ctrl+Alt+N'),
      icon: '<path d="M6 3.5h9l3.5 3.5v13.5H6z" fill="none" stroke-width="2" stroke-linejoin="round"/><path d="M9 11h6M9 15h4" fill="none" stroke-width="2" stroke-linecap="round"/>',
      sub: () => 'Lembretes e listas em papel na borda da tela', run: () => openNotes() },
    { id: 'sounds', title: 'Sons Ambientes', color: '#9d9bff',
      icon: '<path d="M4 13a8 8 0 0 1 16 0" fill="none" stroke-width="2" stroke-linecap="round"/><rect x="3" y="13" width="4.5" height="7" rx="1.8"/><rect x="16.5" y="13" width="4.5" height="7" rx="1.8"/>',
      sub: () => { const a = typeof ambientNow === 'function' && ambientNow(); return a ? `${a.paused ? 'Pausado' : 'Tocando'}: ${a.name}` : 'Chuva, mar, cafeteria e lareira para ouvir'; },
      run: () => openSoundsView() },
    { id: 'water', title: 'Lembrete de Água', color: '#3d9bff',
      icon: '<path d="M12 2.5c3.6 4.4 6.5 8.2 6.5 11.6a6.5 6.5 0 0 1-13 0C5.5 10.7 8.4 6.9 12 2.5z" fill="none" stroke-width="2" stroke-linejoin="round"/>',
      sub: () => (typeof waterSummary === 'function' ? waterSummary() : 'Lembra você de beber água'), run: () => openWaterView() },
  ] },
  { title: 'Sistema e ajustes', kind: 'system', cards: [
    { id: 'keys', title: 'Atalhos do teclado', color: '#98a2b3',
      icon: '<rect x="2" y="6" width="20" height="12" rx="2.5" fill="none" stroke-width="1.9"/><path d="M6 10h.01M10 10h.01M14 10h.01M18 10h.01M7 14h10" fill="none" stroke-width="2" stroke-linecap="round"/>',
      sub: () => 'Ver e trocar os atalhos', run: () => (typeof window.enterKeys === 'function' ? window.enterKeys() : setView('keys')) },
    { id: 'settings', title: 'Ajustes', color: '#8e8e93',
      icon: '<path d="M10.3 2.6a1.7 1.7 0 0 1 3.4 0l.1.9a1.7 1.7 0 0 0 2.5 1.1l.8-.5a1.7 1.7 0 0 1 2.4 2.4l-.5.8a1.7 1.7 0 0 0 1.1 2.5l.9.1a1.7 1.7 0 0 1 0 3.4l-.9.1a1.7 1.7 0 0 0-1.1 2.5l.5.8a1.7 1.7 0 0 1-2.4 2.4l-.8-.5a1.7 1.7 0 0 0-2.5 1.1l-.1.9a1.7 1.7 0 0 1-3.4 0l-.1-.9a1.7 1.7 0 0 0-2.5-1.1l-.8.5a1.7 1.7 0 0 1-2.4-2.4l.5-.8a1.7 1.7 0 0 0-1.1-2.5l-.9-.1a1.7 1.7 0 0 1 0-3.4l.9-.1a1.7 1.7 0 0 0 1.1-2.5l-.5-.8a1.7 1.7 0 0 1 2.4-2.4l.8.5a1.7 1.7 0 0 0 2.5-1.1z" fill="none" stroke-width="2" stroke-linejoin="round"/><circle cx="12" cy="12" r="3" fill="none" stroke-width="2"/>',
      sub: () => 'Todas as configurações', run: () => (typeof window.enterSettings === 'function' ? window.enterSettings(null) : setView('settings')) },
    { id: 'colorsView', title: 'Personalizar', color: '#ff9f0a',
      icon: '<path d="M12 3a9 9 0 1 0 0 18c1 0 1.6-.8 1.6-1.6 0-.5-.2-.9-.5-1.2-.3-.3-.5-.7-.5-1.2 0-.9.7-1.6 1.6-1.6H16a5 5 0 0 0 5-5c0-4-4-7.4-9-7.4z" fill="none" stroke-width="1.9" stroke-linejoin="round"/><circle cx="7.5" cy="11" r="1.4"/><circle cx="10" cy="7" r="1.4"/><circle cx="14.5" cy="7" r="1.4"/>',
      sub: () => 'Cores do Hawk e dos olhos', run: () => { if (typeof window.enterSettings === 'function') window.enterSettings('personalizar'); openColors(); } },
    { id: 'size', title: 'Tamanho', color: '#30d158',
      icon: '<path d="M4 9V4h5M20 15v5h-5M4 4l6 6M20 20l-6-6" fill="none" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>',
      sub: () => 'Tamanho do notch fechado', run: () => { if (typeof window.enterSettings === 'function') window.enterSettings('personalizar'); openSize(); } },
  ] },
];
const FM_CARDS = FM_SECTIONS.flatMap((s) => s.cards);

const FM_TAB_ICO_FALLBACK = {
  markdown: '<svg class="tab-ico" viewBox="0 0 24 24"><path class="fill" d="M6 2h8.5L20 7.5V20a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2z"/><path class="cut" d="M7.5 17.5v-6l2.25 2.75L12 11.5v6M16 11.5v6m-2-2 2 2 2-2"/></svg>',
  timer: '<svg class="tab-ico" viewBox="0 0 24 24"><rect class="fill" x="9.5" y="1.5" width="5" height="3" rx="1"/><path class="fill" d="M17.6 5.6l1.4-1.4 1.6 1.6-1.4 1.4z"/><circle class="fill" cx="12" cy="13.5" r="8.5"/><path class="cut" d="M12 13.5V9M12 13.5l3 2"/></svg>',
};

function fmIcon(c) {
  const s = document.createElement('span');
  s.className = 'fm-ico';
  if (c.img) { const i = document.createElement('img'); i.src = c.img; i.alt = ''; s.append(i); }
  else if (c.wa) { const i = document.createElement('i'); i.className = 'wa-logo'; s.append(i); }
  else if (c.tabIco) { // the same icon as its tab in the bar below
    const t = document.querySelector(`.tab[data-open="${c.tabIco}"] svg, .tab[data-goto="${c.tabIco}"] svg`);
    if (t) s.append(t.cloneNode(true));
    else if (FM_TAB_ICO_FALLBACK[c.tabIco]) s.innerHTML = FM_TAB_ICO_FALLBACK[c.tabIco];
  } else s.innerHTML = FM_SVG(c.icon);
  return s;
}
const fmKbd = (text) => { const k = document.createElement('kbd'); k.className = 'key fm-key'; k.textContent = text; return k; };

// the indicator under an app's key: a state dot, the equalizer (music playing) or a count (messages)
function statusEl(st) {
  const s = document.createElement('span');
  s.className = `fm-status ${st.kind}`;
  if (st.kind === 'eq') { s.innerHTML = '<i></i><i></i><i></i>'; s.append(st.label); }
  else if (st.kind === 'count') s.textContent = st.label;
  else { const d = document.createElement('i'); d.className = 'dot'; s.append(d, st.label); }
  s.title = st.label;
  return s;
}

// an app doing something (working, asking, playing, new messages, just done): its tile is lit
const FM_LIT = ['working', 'attention', 'eq', 'count', 'done'];
// a mosaic tile: the icon (in its own colour) and the key on top; the name and a short line below (for the apps,
// their live state; the description stays as the tooltip)
function fmCard(c, section) {
  const b = document.createElement('button');
  b.className = `fm-card ${section.kind}`;
  b.dataset.fm = c.id;
  b.style.setProperty('--fc', c.color);
  const top = document.createElement('span');
  top.className = 'fm-top';
  top.append(fmIcon(c));
  const qk = typeof window.quickKeyForService === 'function' ? window.quickKeyForService(c.id) : (c.key || '');
  if (qk) top.append(fmKbd(qk));
  else if (c.shortcut) top.append(fmKbd(c.shortcut()));
  const text = document.createElement('span');
  text.className = 'fm-text';
  const t = document.createElement('b');
  t.textContent = c.title;
  const sub = document.createElement('small');
  sub.className = 'fm-sub';
  sub.textContent = c.sub();
  text.append(t, sub);
  if (c.status) {
    const st = c.status();
    text.append(statusEl(st));
    b.classList.toggle('on', FM_LIT.includes(st.kind));
  }
  b.title = sub.textContent;
  b.append(top, text);
  b.addEventListener('click', (e) => { e.stopPropagation(); c.run(); });
  return b;
}

const FM_SVC = {
  claude: 'claude', antigravity: 'antigravity', chatgpt: 'chatgpt', music: 'music', whatsapp: 'whatsapp',
  picker: 'picker', colors: 'picker', ocr: 'ocr', texts: 'ocr', shot: 'shot',
  markdown: 'markitdown', timer: 'timer', devices: 'devices', mic: 'devices',
  convert: 'convert', devkit: 'devkit', phone: 'phone', kvm: 'kvm',
  notes: 'notes', sounds: 'ambient', water: 'water',
};
const fmSvcOn = (cardId) => {
  const svc = FM_SVC[cardId];
  return !svc || ((typeof isServiceUnavailable !== 'function' || !isServiceUnavailable(svc)) && (typeof isServiceOn !== 'function' || isServiceOn(svc)));
};

function renderFullMenu() {
  const root = $('fullMenu');
  if (!root || !fmOn()) return;
  root.replaceChildren(...FM_SECTIONS.map((sec) => {
    const cards = sec.cards.filter((c) => fmSvcOn(c.id) && (!c.show || c.show()));
    if (!cards.length) return document.createTextNode('');
    const box = document.createElement('section');
    box.className = `fm-section ${sec.kind}`;
    const h = document.createElement('h3');
    h.className = 'fm-title';
    h.textContent = sec.title;
    const grid = document.createElement('div');
    grid.className = 'fm-grid';
    grid.append(...cards.map((c) => fmCard(c, sec)));
    box.append(h, grid);
    return box;
  }));
  applySearch();
}

// ---------------------------------------------------------------- "Buscar" (top bar, Ctrl+F)
// Typing keeps only the cards that match (name, description, section, or a word people would use for it),
// and the panel takes the size of what is left. Enter opens the first one; Esc clears the field.
const FM_WORDS = {
  claude: 'ia sessao codigo anthropic terminal', antigravity: 'google gemini tarefas ia',
  music: 'musica spotify tocar player som', chatgpt: 'gpt codex openai chatgpt chat ia resposta', whatsapp: 'zap mensagem conversa contato',
  picker: 'conta gotas cor hex rgb pipeta', colors: 'cores paleta hex copiar',
  ocr: 'texto ocr print captura ler copiar', texts: 'textos copiados historico',
  shot: 'captura print screenshot tela recorte recortar imagem foto anotar desenhar seta printscreen',
  markdown: 'conversor md pdf word excel youtube arquivo', timer: 'cronometro tempo alarme contagem temporizador',
  devices: 'bluetooth fone mouse teclado bateria dongle', mic: 'microfone mudo mutar audio',
  water: 'agua beber hidratacao lembrete copo garrafa',
  sounds: 'sons som ambiente ambientes ruido barulho chuva trovao trovoes mar ondas praia cafeteria cafe lareira fogo relaxar foco concentrar dormir',
  devkit: 'kit desenvolvedor dev programador gerador gerar cpf cnpj placa carro veiculo sus cns cartao credito teste luhn contador caracteres palavras comparador comparar diferenca diff texto qr qrcode qr code leitor ler imagem print pix link',
  kvm: 'compartilhamento compartilhar mouse teclado kvm dois pcs computadores notebook rede cursor borda monitor',
  phone: 'gerenciar arquivos celular telefone android smartphone wifi wi-fi qr qrcode fotos imagens videos audios galeria whatsapp transferir enviar baixar pasta',
  notes: 'notas nota lembrete fazer afazer checklist tarefa tarefas lista papel post-it',
  convert: 'converter conversao formato arquivo imagem video audio pdf word excel png jpg mp3 mp4',
  keys: 'atalhos teclas teclado', settings: 'ajustes configuracoes opcoes preferencias',
  colorsView: 'personalizar cores tema aparencia olhos', size: 'tamanho notch largura altura',
};
const fold = (s) => String(s || '').normalize('NFD').replace(/[̀-ͯ]/g, '').toLowerCase();
let fmQuery = '';
function applySearch() {
  const root = $('fullMenu');
  if (!root) return;
  const words = fold(fmQuery).split(/\s+/).filter(Boolean);
  let shown = 0;
  root.querySelectorAll('.fm-section').forEach((sec) => {
    let n = 0;
    sec.querySelectorAll('.fm-card').forEach((card) => {
      const c = FM_CARDS.find((x) => x.id === card.dataset.fm);
      const hay = fold(`${c.title} ${card.querySelector('.fm-sub').textContent} ${sec.querySelector('.fm-title').textContent} ${FM_WORDS[c.id] || ''}`);
      const ok = words.every((w) => hay.includes(w));
      card.hidden = !ok;
      if (ok) n++;
    });
    sec.hidden = n === 0;
    shown += n;
  });
  let empty = root.querySelector('.fm-empty');
  if (!shown && words.length) {
    if (!empty) { empty = document.createElement('p'); empty.className = 'fm-empty'; root.append(empty); }
    empty.textContent = `Nada encontrado para "${fmQuery.trim()}"`;
  } else if (empty) empty.remove();
}
function setSearch(q) {
  const was = fmOn();
  fmQuery = q;
  if (fmOn() !== was) { applyMode(); return; } // compact <-> full menu (applyMode filters and fits the panel)
  applySearch();
  if (expanded && view === 'home') fitPanel(); // the panel takes the size of what is left
}
// the full menu on or off, for what is set now: the cards, the search field's place, the panel's width
let fmShown = null;
window.invalidateFullMenu = () => { fmShown = null; };
function applyMode() {
  const on = fmOn();
  document.body.classList.toggle('full-menu', on);
  document.body.classList.toggle('fm-always', fullMenu); // the "Apps" tab is not needed then
  document.body.classList.toggle('fm-temp', fmTemp && !fullMenu);
  // four columns at the widest panel (and in Ajustes); compact, the width music.js gives the featured cards
  document.documentElement.style.setProperty('--panel-w', (on || ['settings', 'colors', 'menucolors', 'eyes', 'size', 'keys', 'devkit', 'quicktab-pick'].includes(view)) ? '744px' : compactW);
  if (on && fmShown !== true) renderFullMenu(); else applySearch();
  fmShown = on;
  if (expanded && view === 'home') fitPanel();
}
// "Apps" (tab and key G): the full menu for this opening; again, back to the featured cards
function toggleApps() {
  if (typeof window.guardUnsavedCust === 'function' && window.guardUnsavedCust(() => toggleApps())) return;
  if (fullMenu) {
    if (view !== 'home') setView('home');
    return;
  }
  pinned = true;
  if (view !== 'home') {
    fmTemp = true;
    setView('home');
  } else {
    fmTemp = !fmTemp;
  }
  applyMode();
}
// Início (tab or R) leaves "Apps": back to the featured cards
function leaveApps() { if (fmTemp) { fmTemp = false; applyMode(); } }
(() => {
  const tab = $('appsTab');
  if (tab) tab.addEventListener('click', toggleApps);
  const home = document.querySelector('.tab[data-goto="home"]');
  if (home) home.addEventListener('click', leaveApps);
})();
function focusSearch() {
  if (view !== 'home') setView('home');
  const i = $('fmSearchInput');
  i.focus(); // right away, so the next letters already go into the field (not to the panel's keys: O, P, R...)
  api.focus(true); // opened by the mouse, the panel does not have the keyboard yet
  // taking the keyboard makes the window refocus: the field gets it back once that is done
  [60, 200].forEach((ms) => setTimeout(() => { if (document.activeElement !== i) i.focus(); }, ms));
}
(() => {
  const input = $('fmSearchInput');
  if (!input) return;
  input.addEventListener('input', () => setSearch(input.value));
  input.addEventListener('pointerdown', () => api.focus(true));
  input.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && input.value) { e.stopPropagation(); e.preventDefault(); input.value = ''; setSearch(''); return; }
    if (e.key === 'Escape') { input.blur(); return; } // empty: Esc does what it always did (closes the panel)
    if (e.key === 'Enter') {
      e.preventDefault();
      const first = $('fullMenu').querySelector('.fm-card:not([hidden])');
      if (first) first.click();
    }
  });
  // Ctrl+F with the panel open: straight into the field, from any screen (compact or full menu)
  document.addEventListener('keydown', (e) => {
    if (!expanded || !e.ctrlKey || e.altKey || e.key.toLowerCase() !== 'f') return;
    e.preventDefault();
    focusSearch();
  });
})();
// the field starts empty every time the panel opens
function resetSearch() {
  const input = $('fmSearchInput');
  if (input && input.value) input.value = '';
  // and lets go of the keyboard: opened again, the panel's keys (R T Y U I O P) work; Ctrl+F or a click goes back in
  if (input && document.activeElement === input) input.blur();
  if (fmQuery) setSearch('');
}

// the texts that change (session state, the song, messages, the microphone), updated in place: no rebuild,
// so nothing moves under the mouse
function refreshFullMenu() {
  if (!fmOn()) return;
  FM_CARDS.forEach((c) => {
    const card = document.querySelector(`.fm-card[data-fm="${c.id}"]`);
    if (!card) return;
    const sub = c.sub();
    const s = card.querySelector('.fm-sub');
    if (s.textContent !== sub) { s.textContent = sub; card.title = sub; }
    if (c.status) {
      const now = c.status();
      const old = card.querySelector('.fm-status');
      if (!old || old.className !== `fm-status ${now.kind}` || old.title !== now.label) old.replaceWith(statusEl(now));
      card.classList.toggle('on', FM_LIT.includes(now.kind));
    }
  });
  if (fmQuery) applySearch(); // a description changed: the filter is checked again
}

// ---------------------------------------------------------------- the final height, before opening

let fmChrome = 0; // the panel around the cards (padding, top bar, tabs): measured once it has been open
let fmInnerW = 0; // the width the cards get in the open panel
// what the open panel needs for the full menu, measured on a copy of the cards laid out off screen at the open
// panel's width (the real ones are laid out at the closed notch's width while it is closed)
function fullMenuContentHeight() {
  const src = $('fullMenu');
  if (!src) return 0;
  const panelW = parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--panel-w')) || 744;
  const width = fmInnerW || panelW - 38; // .panel's side padding and main's margins (706 at 744)
  const copy = src.cloneNode(true);
  copy.removeAttribute('id');
  copy.style.cssText = `position:fixed;left:-10000px;top:0;width:${width}px;height:auto;overflow:visible;visibility:hidden;display:flex;`;
  document.body.append(copy);
  const h = copy.scrollHeight;
  copy.remove();
  return h;
}
const fullMenuHeight = () => Math.ceil(fullMenuContentHeight() + (fmChrome || 95)); // 95: top bar, tabs, paddings
// core.js asks this before opening: the height a tall screen will want (0 = no need to size it first)
function tallOpenHeight(v) {
  if (!fmOn() || v !== 'home') return 0;
  return fullMenuHeight();
}
// once open, the real numbers are learned for next time (core.js measures the panel)
function learnFullMenuChrome(total) {
  const fm = $('fullMenu');
  if (!fm || !fmOn() || !expanded) return;
  fmInnerW = fm.clientWidth || fmInnerW;
  // the same off-screen measure as before opening, so the next estimate lands exactly on what core.js asks for
  const inner = fullMenuContentHeight();
  if (total > inner) fmChrome = total - inner;
}

api.onSettings((s) => {
  fullMenu = s.fullMenu === true;
  fmFlags.colorPicker = s.colorPicker !== false;
  fmFlags.textGrab = s.textGrab !== false;
  // music.js (loaded before) just set the compact width for the featured cards: kept for coming back to it
  compactW = document.documentElement.style.getPropertyValue('--panel-w') || compactW;
  fmShown = null; // a card may have been turned on / off: rebuilt
  applyMode();
});
// fresh texts each time the panel opens, and every second while the full menu is on screen
let fmWasOpen = false;
new MutationObserver(() => {
  if (expanded && !fmWasOpen && fmOn()) refreshFullMenu();
  // closed: the search and "Apps" go, so it opens as set (compact, or the full menu with every card)
  if (!expanded && fmWasOpen) { resetSearch(); if (fmTemp) { fmTemp = false; applyMode(); } }
  fmWasOpen = expanded;
}).observe(island, { attributes: true, attributeFilter: ['class'] });
setInterval(() => { if (fmOn() && expanded && view === 'home') refreshFullMenu(); }, 1000);
