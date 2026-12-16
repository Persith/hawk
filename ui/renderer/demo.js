/* Hawk panel (src/renderer): Demo mode: when the page runs in a plain browser (no window.hawk), fake events drive the panel. */
// ---------------------------------------------------------------- demo mode
// Used when the page runs in a plain browser (npm run preview): fake events.
const demoWater = { every: 0, next: 0, paused: false, due: false };
function demoWaterTick() { const h = window.__demoWater; if (h) h({ ...demoWater }); }
setInterval(() => {
  if (demoWater.every && !demoWater.paused && !demoWater.due && Date.now() >= demoWater.next) { demoWater.due = true; demoWaterTick(); }
}, 500);
function makeDemoApi() {
  const handlers = { claude: [], ag: [], gpt: [], media: [], toggle: [], settings: [], permClosed: [], services: [], shortcuts: [] };
  const demoServices = {
    water: true, timer: true, ambient: true, notes: true, shot: true, picker: true, ocr: true,
    convert: true, markitdown: true, devkit: true, claude: true, antigravity: true, chatgpt: true,
    whatsapp: true, music: true, devices: true, phone: true, kvm: true,
  };
  const demoSettings = {
    followMouse: true, clockMode: false, glow: true, musicAnim: true, musicPeek: true, claude: true, antigravity: true,
    agReplies: true, chatgpt: false, whatsapp: true, waAiReady: false, waSuggest: false, waSuggestAll: false, colorPicker: true, textGrab: true,
    approvals: true, autostart: false, convert: true, convertGlobal: true,
    convFolder: 'C:/Users/demo/Documents/Arquivos convertidos', markitdown: true,
    mdFolder: 'C:/Users/demo/Documents/MDs do Hawk', services: demoServices,
    quickTabs: ['claude', 'antigravity', 'music', 'whatsapp', 'markitdown', 'timer'],
  };
  const DEMO_SHORTCUT_DEFS = [
    { id: 'toggle', def: 'Control+Alt+KeyH', name: 'Abre e fecha o painel', serviceId: 'geral', serviceName: 'Geral' },
    { id: 'prev', def: 'Control+Alt+KeyJ', name: 'Música: volta', serviceId: 'music', serviceName: 'Música' },
    { id: 'play', def: 'Control+Alt+KeyK', name: 'Música: pausa ou toca', serviceId: 'music', serviceName: 'Música' },
    { id: 'next', def: 'Control+Alt+KeyL', name: 'Música: passa', serviceId: 'music', serviceName: 'Música' },
    { id: 'voldown', def: 'Control+Alt+Comma', name: 'Abaixa o volume da música', serviceId: 'music', serviceName: 'Música' },
    { id: 'volup', def: 'Control+Alt+Period', name: 'Aumenta o volume da música', serviceId: 'music', serviceName: 'Música' },
    { id: 'mic', def: 'Control+Alt+KeyM', name: 'Muta e desmuta o microfone', serviceId: 'devices', serviceName: 'Bluetooth e Dispositivos' },
    { id: 'bt', def: 'Control+Alt+KeyB', name: 'Dispositivos conectados', serviceId: 'devices', serviceName: 'Bluetooth e Dispositivos' },
    { id: 'timer', def: 'Control+Alt+KeyP', name: 'Temporizador', serviceId: 'timer', serviceName: 'Temporizador' },
    { id: 'picker', def: 'Control+Alt+KeyC', name: 'Coletor de Cor', serviceId: 'picker', serviceName: 'Coletor de Cor' },
    { id: 'colors', def: 'Control+Alt+KeyV', name: 'Lista de cores', serviceId: 'picker', serviceName: 'Coletor de Cor' },
    { id: 'ocr', def: 'Control+Alt+KeyT', name: 'Coletor de texto', serviceId: 'ocr', serviceName: 'Coletor de Texto' },
    { id: 'texts', def: 'Control+Alt+KeyY', name: 'Lista de textos', serviceId: 'ocr', serviceName: 'Coletor de Texto' },
    { id: 'shot', def: 'Control+Alt+KeyS', name: 'Captura de Tela', serviceId: 'shot', serviceName: 'Captura de Tela' },
    { id: 'notes', def: 'Control+Alt+KeyN', name: 'Nova nota', serviceId: 'notes', serviceName: 'Notas e A Fazer' },
  ];
  const demoAccels = Object.fromEntries(DEMO_SHORTCUT_DEFS.map((d) => [d.id, d.def]));
  const fmtAccel = (s) => s.split('+').map((p) => {
    if (p === 'Control') return 'Ctrl';
    if (p === 'Super') return 'Win';
    if (p.startsWith('Key')) return p.slice(3);
    if (p.startsWith('Digit')) return p.slice(5);
    if (p === 'Comma') return ',';
    if (p === 'Period') return '.';
    return p;
  }).join('+');
  const buildDemoShortcuts = () => DEMO_SHORTCUT_DEFS.map((d) => ({
    id: d.id,
    accel: demoAccels[d.id],
    label: fmtAccel(demoAccels[d.id]),
    default: fmtAccel(d.def),
    isDefault: demoAccels[d.id] === d.def,
    ok: true,
    off: (d.serviceId !== 'geral' && demoServices[d.serviceId] === false)
      || (d.serviceId === 'picker' && demoSettings.colorPicker === false)
      || (d.serviceId === 'ocr' && demoSettings.textGrab === false),
    serviceId: d.serviceId,
  }));
  const emit = (k, v) => handlers[k].forEach((fn) => fn(v));
  const art = (() => {
    const c = document.createElement('canvas');
    c.width = c.height = 64;
    const x = c.getContext('2d');
    const g = x.createLinearGradient(0, 0, 64, 64);
    g.addColorStop(0, '#ff3d6e'); g.addColorStop(1, '#7a0f3a');
    x.fillStyle = g; x.fillRect(0, 0, 64, 64);
    x.fillStyle = 'rgba(255,255,255,.85)'; x.beginPath(); x.arc(44, 20, 8, 0, 7); x.fill();
    return c.toDataURL();
  })();
  let playing = true;
  let position = 42;
  let updated = Date.now();
  let volume = 0.6;
  const track = () => ({
    present: true, title: 'Golden Hour Drive', artist: 'Nova Lane', app: 'Spotify.exe', playing, art,
    duration: 215, position, updated, canSeek: true, volume,
  });
  const base = { session_id: 'demo', cwd: 'C:/code/webshop' };
  const script = [
    [800, { hook_event_name: 'UserPromptSubmit', prompt: 'Corrija o total do checkout para aplicar o imposto certo' }],
    [1500, { hook_event_name: 'PreToolUse', tool_name: 'Read', tool_input: { file_path: 'src/checkout.ts' } }],
    [2500, { hook_event_name: 'PreToolUse', tool_name: 'Edit', tool_input: { file_path: 'src/checkout.ts', new_string: 'const total = sum(items) * (1 + VAT)' } }],
    [3000, { hook_event_name: 'PreToolUse', tool_name: 'Bash', tool_input: { command: 'npm test -- checkout' } }],
    [3000, { hook_event_name: 'Stop', last_assistant_message: 'Pronto! O total agora soma o imposto do jeito certo. Os 48 testes passam.' }],
  ];
  // ?permission in the URL: a second session asks to run a command and waits for the buttons
  const askDemo = new URLSearchParams(location.search).has('permission');
  let reqId = 0;
  function run() {
    let t = 0;
    script.forEach(([dt, evt]) => { t += dt; setTimeout(() => emit('claude', { ...base, ...evt }), t); });
    if (askDemo) {
      const other = { session_id: 'demo2', cwd: 'C:/code/api-pagamentos' };
      setTimeout(() => emit('claude', { ...other, hook_event_name: 'UserPromptSubmit', prompt: 'Limpe e reinstale as dependências' }), 1200);
      setTimeout(() => emit('claude', { ...other, hook_event_name: 'PermissionRequest', tool_name: 'Bash', hawk_request_id: ++reqId,
        tool_input: { command: 'rm -rf node_modules && npm ci' } }), 6500);
      return;
    }
    setTimeout(run, t + 14000);
  }
  // ?gif: the site's animations (marca/gifs) drive the panel by postMessage instead of the demo session:
  // {emit: 'claude'|'ag'|'gpt', v: event}, {view, expand}, {click: selector}, {collapse: true}, {measure: selector, key}
  const gifMode = new URLSearchParams(location.search).has('gif');
  if (gifMode) {
    document.documentElement.classList.add('gif-mode');
    window.addEventListener('message', (e) => {
      const d = e.data || {};
      if (d.emit) emit(d.emit, d.v);
      if (d.view) { pinned = true; setView(d.view); }
      if (d.expand && !expanded) setExpanded(true);
      if (d.collapse && expanded) setExpanded(false);
      if (d.click) { const el = document.querySelector(d.click); if (el) el.click(); }
      // {measure: selector, key}: answers where that (visible) element is, so the animation's cursor can aim at it
      if (d.measure) {
        const el = [...document.querySelectorAll(d.measure)].find((x) => x.offsetParent);
        const b = el && el.getBoundingClientRect();
        if (b && e.source) e.source.postMessage({ measured: d.key, x: b.x + b.width / 2, y: b.y + b.height / 2 }, '*');
      }
    });
  }
  setTimeout(() => {
    if (gifMode) return;
    emit('media', track());
    emit('toggle');
    run();
  }, 300);
  return {
    onClaude: (fn) => handlers.claude.push(fn),
    onAntigravity: (fn) => handlers.ag.push(fn),
    onChatgpt: (fn) => handlers.gpt.push(fn),
    codexCli: async () => '',
    gptOpen: async () => false,
    onMedia: (fn) => handlers.media.push(fn),
    onToggle: (fn) => handlers.toggle.push(fn),
    answerQuestion: (id) => { setTimeout(() => handlers.permClosed.forEach((fn) => fn({ id, decision: 'answered' }))); },
    openReply: () => {},
    openReplyView: () => {},
    onReplyReady: () => {},
    openWhatsApp: () => {},
    onWaContacts: (fn) => setTimeout(() => fn(3)),
    onWaBridge: () => {},
    onWaSuggestions: () => {},
    onWaInbox: (fn) => setTimeout(() => fn({ status: 'ok', items: [{ id: 1, time: Date.now(), title: 'Maria', body: 'Chego em 10 minutos' }] })),
    waAiTest: () => new Promise((resolve) => {
      setTimeout(() => {
        demoSettings.waAiReady = true;
        handlers.settings.forEach((fn) => fn(demoSettings));
        resolve({ ok: true });
      }, 450);
    }),
    openExternal: (url) => { if (typeof url === 'string' && /^https?:\/\//i.test(url)) window.open(url, '_blank', 'noopener'); },
    permission: (id, decision) => {
      const answered = decision === 'terminal' ? null : decision;
      setTimeout(() => handlers.permClosed.forEach((fn) => fn({ id, decision: answered })));
      if (answered) setTimeout(() => emit('claude', { session_id: 'demo2', cwd: 'C:/code/api-pagamentos', hook_event_name: 'PostToolUse' }), 50);
    },
    onPermissionClosed: (fn) => handlers.permClosed.push(fn),
    setInteractive: () => {},
    focus: () => {},
    drag: () => {},
    onLook: (fn) => addEventListener('mousemove', (e) => fn({ x: e.clientX, y: e.clientY })),
    onSettings: (fn) => { handlers.settings.push(fn); setTimeout(() => fn(demoSettings)); },
    onEdge: (fn) => fn({ edge: new URLSearchParams(location.search).get('edge') || 'top' }),
    media: (a, v) => {
      if (a === 'toggle') { position += playing ? (Date.now() - updated) / 1000 : 0; updated = Date.now(); playing = !playing; }
      if (a === 'seek') { position = v; updated = Date.now(); }
      if (a === 'volume') volume = v;
      emit('media', track());
    },
    setSetting: (k, v) => { demoSettings[k] = v; handlers.settings.forEach((fn) => fn(demoSettings)); },
    setQuickTabs: async (tabs) => {
      if (Array.isArray(tabs) && tabs.length === 6) demoSettings.quickTabs = [...tabs];
      handlers.settings.forEach((fn) => fn(demoSettings));
      return demoSettings.quickTabs;
    },
    setColor: (k, v) => { demoSettings[k] = v; handlers.settings.forEach((fn) => fn(demoSettings)); },
    setSize: (k, v) => { demoSettings[k] = v; handlers.settings.forEach((fn) => fn(demoSettings)); },
    setEyeTheme: (v) => { demoSettings.eyeTheme = v === 'padrao' ? null : v; handlers.settings.forEach((fn) => fn(demoSettings)); },
    panelHeight: async (h) => Math.min(h, window.innerHeight - 98),
    appCmd: () => {},
    // Temporizador (timer-view.js, countdown.js): the end time kept here, as src-tauri/src/timer.rs does
    onTimer: (fn) => { handlers.timer = fn; },
    onTimerShow: () => {},
    timerSeen: () => {},
    timerStart: (sec) => handlers.timer && handlers.timer({ end: Date.now() + sec * 1000, done: false }),
    timerStop: () => handlers.timer && handlers.timer({ end: null, done: false }),
    // Lembrete de Água (water.js), kept here as src-tauri/src/water.rs does (no saving)
    onWater: (fn) => { window.__demoWater = fn; },
    waterState: async () => demoWater,
    // Atualização Automática: window.__demoUpdate({ state: 'available', version: '9.9.9' }) shows the notice
    onUpdate: (fn) => { window.__demoUpdate = fn; },
    updateState: async () => ({ state: 'none', current: '2.0.0', autoCheck: true }),
    updateCheck: () => {}, updateInstall: () => {}, updateLater: () => {}, updateAuto: () => {},
    waterSet: (sec) => { Object.assign(demoWater, { every: sec, next: Date.now() + sec * 1000, paused: false, due: false }); demoWaterTick(); },
    waterOff: () => { Object.assign(demoWater, { every: 0, paused: false, due: false }); demoWaterTick(); },
    waterPause: () => { if (demoWater.every) Object.assign(demoWater, { paused: true, due: false }); demoWaterTick(); },
    waterDrank: () => { Object.assign(demoWater, { due: false, next: Date.now() + demoWater.every * 1000 }); demoWaterTick(); },
    // Conversão de arquivos (convert.js, conv-settings.js): a fake analysis and conversion
    onConvDrag: (fn) => { window.__demoConvDrag = fn; },
    onConvProgress: (fn) => { window.__demoConvProgress = fn; },
    onConvDone: (fn) => { window.__demoConvDone = fn; },
    onConvEngine: (fn) => { window.__demoConvEngine = fn; },
    convAnalyze: async (p) => {
      const name = p.split(/[\\/]/).pop();
      if (/\.exe$/i.test(name)) return { ok: false, reason: 'blocked', name };
      if (/\.mp4$/i.test(name)) return { ok: true, name, kind: 'mp4', label: 'Vídeo (MP4)', need: { id: 'ffmpeg', name: 'FFmpeg' }, formats: [] };
      const f = (fmt, group, missing = []) => ({ fmt, group, engines: ['magick'], missing });
      return { ok: true, path: p, name, kind: 'heic', label: 'Foto HEIC (HEIC)', need: null, formats: [
        f('jpg', 'Imagem'), f('png', 'Imagem'), f('webp', 'Imagem'), f('avif', 'Imagem'), f('jxl', 'Imagem'), f('gif', 'Imagem'), f('bmp', 'Imagem'),
        f('tiff', 'Imagem'), f('ico', 'Imagem'), f('tga', 'Imagem'), f('svg', 'Vetor'), f('pdf', 'Documento'), f('txt', 'Texto (OCR)')] };
    },
    convConvert: async (p, fmt) => {
      setTimeout(() => window.__demoConvProgress && window.__demoConvProgress({ msg: 'Convertendo a imagem' }), 300);
      setTimeout(() => window.__demoConvDone && window.__demoConvDone({ ok: true, path: `C:/Arquivos convertidos/foto.${fmt}`, isDir: false, name: `foto.${fmt}` }), 1500);
      return { ok: true };
    },
    convReveal: () => {},
    convPick: async () => 'C:/Users/demo/Fotos/foto.heic',
    convFolder: async () => ({ ok: true, path: 'C:/Users/demo/Documents/Arquivos convertidos' }),
    convState: async () => ({ folder: 'C:/Users/demo/Documents/Arquivos convertidos', engines: [
      { id: 'ffmpeg', name: 'FFmpeg', what: 'Vídeo e áudio (e GIF, frames e legendas)', mb: 110, ready: false },
      { id: 'magick', name: 'ImageMagick e VTracer', what: 'Imagens, fotos RAW, PSD, ícones e vetor (SVG)', mb: 15, ready: true },
      { id: 'ocr', name: 'Reconhecimento de texto (OCR)', what: 'Texto de imagens e PDFs escaneados: o do próprio Windows', mb: 0, builtin: true, ready: true },
      { id: 'office', name: 'LibreOffice', what: 'Word, Excel e PowerPoint (e para PDF com fidelidade)', mb: 350, ready: false },
    ] }),
    convInstall: (id) => { let pct = 0; const t = setInterval(() => { pct += 15; window.__demoConvEngine && window.__demoConvEngine({ id, state: pct >= 100 ? 'ready' : 'running', pct, msg: `Baixando: ${pct} de ~100 MB` }); if (pct >= 100) clearInterval(t); }, 300); },
    convCancel: () => {},
    convRemove: async () => true,
    convToMd: () => {},
    // Notas e A Fazer (notes-pins.js): two notes pinned on the Hawk
    onNotes: (fn) => { window.__demoNotes = fn; },
    onNotesShow: (fn) => { window.__demoNotesShow = fn; },
    notesState: async () => window.__demoNotesState || ({ notes: [
      { id: 'a', kind: 'todo', color: '#D8B006', place: 'pinned', items: [] },
      { id: 'b', kind: 'lembrete', color: '#23B089', place: 'pinned', text: 'Reunião' },
    ], full: false }),
    notesNew: (kind) => { window.__lastNotesNewKind = kind || 'lembrete'; },
    notesUnpin: () => {},
    notesPick: () => {},
    onMic: () => {},
    onBtConnected: () => {},
    onBtLow: () => {},
    onBtShow: (fn) => { handlers.btShow = fn; },
    devCmd: (cmd) => {
      if (cmd === 'show' && handlers.btShow) {
        handlers.btShow([
          { id: 'buds', name: 'Galaxy Buds2 Pro', kind: 'fone', battery: 85, buds: true },
          { id: 'mx', name: 'MX Master 3S', kind: 'mouse', battery: 70 },
        ]);
      }
    },
    onPicker: () => {},
    onPickerPicked: () => {},
    onPickerListShow: () => {},
    pickerToggle: () => {},
    pickerList: async () => [],
    onOcr: () => {},
    onKvmControl: (fn) => { window.__demoKvmControl = fn; },
    onOcrDone: () => {},
    onShotDone: () => {},
    ocrToggle: () => {},
    ocrList: async () => [],
    shotToggle: () => {},
    devkitOpen: (tool) => {
      if (!tool && typeof window.openDevkitView === 'function') {
        window.openDevkitView();
        return;
      }
      window.__lastDevkitTool = tool || 'cpf';
    },
    phoneOpen: () => {},
    kvmOpen: () => {},
    openMarkdown: () => {},
    servicesState: async () => ({ ...demoServices }),
    setService: async (id, on) => {
      demoServices[id] = !!on;
      handlers.services.forEach((fn) => fn({ ...demoServices }));
      handlers.shortcuts.forEach((fn) => fn(buildDemoShortcuts()));
      return { ok: true, services: { ...demoServices } };
    },
    onServices: (fn) => handlers.services.push(fn),
    shortcuts: async () => buildDemoShortcuts(),
    onShortcuts: (fn) => handlers.shortcuts.push(fn),
    pauseShortcuts: async () => {},
    setShortcut: async (action, accel) => {
      const clash = DEMO_SHORTCUT_DEFS.find((d) => d.id !== action && demoAccels[d.id] === accel);
      if (clash) {
        if (clash.serviceId !== 'geral' && demoServices[clash.serviceId] === false) {
          return {
            ok: false,
            conflictDisabled: {
              action: clash.id,
              serviceId: clash.serviceId,
              serviceName: clash.serviceName,
              accel,
              label: fmtAccel(accel),
            },
            list: buildDemoShortcuts(),
          };
        }
        return {
          ok: false,
          error: `${fmtAccel(accel)} já é usado por "${clash.name}".`,
          list: buildDemoShortcuts(),
        };
      }
      demoAccels[action] = accel;
      const list = buildDemoShortcuts();
      handlers.shortcuts.forEach((fn) => fn(list));
      return { ok: true, list };
    },
    swapShortcut: async (action, accel) => {
      const clash = DEMO_SHORTCUT_DEFS.find((d) => d.id !== action && demoAccels[d.id] === accel);
      if (clash) {
        const old = demoAccels[action];
        demoAccels[clash.id] = old;
      }
      demoAccels[action] = accel;
      const list = buildDemoShortcuts();
      handlers.shortcuts.forEach((fn) => fn(list));
      return { ok: true, list };
    },
    resetShortcut: async (action) => {
      if (action) {
        const d = DEMO_SHORTCUT_DEFS.find((x) => x.id === action);
        if (d) demoAccels[action] = d.def;
      } else {
        DEMO_SHORTCUT_DEFS.forEach((d) => { demoAccels[d.id] = d.def; });
      }
      const list = buildDemoShortcuts();
      handlers.shortcuts.forEach((fn) => fn(list));
      return { ok: true, list };
    },
  };
}
