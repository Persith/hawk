/* Hawk: the same window APIs the Electron preloads gave the pages (window.hawk, window.wa, window.reply),
   on top of Tauri. Every call goes to one Rust command, "ipc", with the old channel name; every message
   from Rust is a Tauri event with the old channel name. So the page code is unchanged.
   Load it first: <script src="../shared/tauri-bridge.js" data-api="hawk|wa|reply"></script> */
(() => {
  const T = window.__TAURI__;
  if (!T) return;
  const call = (channel, ...args) => T.core.invoke('ipc', { channel, args });
  const send = (channel, ...args) => { call(channel, ...args).catch((e) => console.error(channel, e)); };
  const on = (event) => (fn) => { T.event.listen(event, (e) => fn(e.payload)); };
  const api = document.currentScript && document.currentScript.dataset.api;

  // spelling: WebView2 underlines and suggests on right-click by itself; the old click-to-suggest is not needed
  const spelling = { checkAt: () => {}, onSpell: () => {}, replaceWord: () => {} };

  // The WhatsApp and reply windows have no frame: their top bar (.top, "-webkit-app-region: drag" in Electron)
  // moves the window. In Tauri that is startDragging(), on a press on the bar but not on its buttons (nor on a
  // label: a switch drawn by its <label>, like "Ativar compartilhamento", would start a drag instead of a click).
  if (api === 'wa' || api === 'reply' || api === 'buds' || api === 'notes' || api === 'md' || api === 'ocrtext' || api === 'shot' || api === 'devkit' || api === 'phone' || api === 'kvm' || api === 'onboarding-linux') {
    window.addEventListener('mousedown', (e) => {
      if (e.button !== 0 || !e.target.closest('.top') || e.target.closest('button, input, label, a, select, textarea, [role="button"]')) return;
      T.window.getCurrentWindow().startDragging().catch(() => {});
    });
  }

  // Fallback theme class synced with XDG Desktop Portal `color-scheme` on Linux WebKitGTK
  const applyLinuxTheme = (payload) => {
    const scheme = payload && typeof payload === 'object' ? payload.theme : payload;
    if (scheme === 'light' || scheme === 'dark') {
      document.documentElement.classList.toggle('theme-light', scheme === 'light');
      document.documentElement.classList.toggle('theme-dark', scheme === 'dark');
    }
  };
  T.event.listen('linux-theme', (e) => applyLinuxTheme(e && e.payload));
  call('platform-info').then((info) => { if (info && info.theme) applyLinuxTheme(info.theme); }).catch(() => {});

  if (api === 'hawk') {
    window.hawk = {
      onClaude: on('claude-event'),
      onAntigravity: on('antigravity'),
      onMedia: on('media'),
      onMediaKey: on('media-key'), // Ctrl+Alt+J / K / L or , / . (volume) pressed (src-tauri/src/main.rs)
      onToggle: on('toggle'),
      // microphone muted or not (Ctrl+Alt+M) and the Bluetooth devices (src-tauri/src/devices.rs)
      onMic: on('mic'),
      onBtDevices: on('bt-devices'),
      onBtConnected: on('bt-connected'),
      onBtLow: on('bt-low'),
      onBtShow: on('bt-show'),
      // the Temporizador (Ctrl+Alt+P, src-tauri/src/timer.rs): { end, done }; seen = the panel was opened after it ended
      onTimer: on('timer'),
      timerSeen: () => send('timer-seen'),
      timerStart: (seconds) => send('timer-start', seconds),
      timerStop: () => send('timer-stop'),
      onTimerShow: on('timer-show'), // Ctrl+Alt+P: the Temporizador screen (timer-view.js)
      // Lembrete de Água (src-tauri/src/water.rs, water.js): { every, next, paused, due }
      onWater: on('water'),
      waterState: () => call('water-state'),
      waterSet: (seconds) => send('water-set', seconds),
      waterOff: () => send('water-off'),
      waterPause: () => send('water-pause'),
      waterDrank: () => send('water-drank'),
      // Atualização Automática (src-tauri/src/updater.rs, update.js): { state, current, version, notes, progress, error, hidden, autoCheck }
      onUpdate: on('update'),
      updateState: () => call('update-state'),
      updateCheck: () => send('update-check'),
      updateInstall: () => send('update-install'),
      updateLater: () => send('update-later'),
      updateAuto: (on) => send('update-auto', on),
      // Conversão de arquivos (src-tauri/src/conv.rs, conv_engines.rs; convert.js, conv-settings.js)
      onConvDrag: on('conv-drag'),         // { phase: start | end (anywhere) | enter | leave | drop (on Hawk), paths }
      onConvProgress: on('conv-progress'), // { msg }
      onConvDone: on('conv-done'),         // { ok, path, isDir, name, error }
      onConvEngine: on('conv-engine'),     // { id, state, pct, msg }
      convAnalyze: (path) => call('conv-analyze', path),
      convConvert: (path, fmt) => call('conv-convert', path, fmt),
      convReveal: (path) => send('conv-reveal', path),
      convPick: () => call('conv-pick'),
      convFolder: (create) => call('conv-folder', create),
      convState: () => call('conv-state'),
      convInstall: (id) => send('conv-engine-install', id),
      convDistroInstall: (id) => call('conv-engine-distro-install', id),
      convCancel: () => send('conv-engine-cancel'),
      convRemove: (id) => call('conv-engine-remove', id),
      convToMd: (path) => send('conv-md', path),
      // Notas e A Fazer (src-tauri/src/notes.rs; notes-pins.js): the pinned ones, bringing back, the bin
      onNotes: on('notes'),
      onNotesShow: on('notes-show'),
      notesState: () => call('notes-state'),
      notesNew: (kind) => send('notes-new', kind || ''),
      notesUnpin: (ids) => send('notes-unpin', ids),
      notesPick: () => send('notes-pick'),
      // Samsung Galaxy Buds: the settings window for these Buds (src-tauri/src/buds.rs)
      openBuds: (id, name) => send('buds-open', id, name),
      // the Coletor de Cor (Ctrl+Alt+C, src-tauri/src/picker.rs): the live colour, the one taken, copying
      onPicker: on('picker'),
      onPickerPicked: on('picker-picked'),
      onPickerListShow: on('picker-list-show'), // Ctrl+Alt+V: the colours taken
      // the Coletor de texto (Ctrl+Alt+T, src-tauri/src/ocr.rs): selecting, the text read, the list (Ctrl+Alt+Y)
      onOcr: on('ocr'),
      onOcrDone: on('ocr-done'),
      onOcrListShow: on('ocr-list-show'),
      // Compartilhamento de Mouse (src-tauri/src/kvm/link.rs): who has the mouse now, for the notice under the notch
      onKvmControl: on('kvm-control'),            // {state: 'controlling'|'controlled'|'idle', pcId, name}
      ocrCopy: (i) => call('ocr-copy', i),
      ocrView: (i) => send('ocr-view', i),
      // Captura de Tela (Ctrl+Alt+S, src-tauri/src/shot.rs): the same selection; copied / saved from its window
      shotToggle: () => send('shot-toggle'),
      devkitOpen: (tool) => (tool ? send('devkit-open', String(tool)) : typeof window.openDevkitView === 'function' ? window.openDevkitView() : send('devkit-open', '')),
      phoneOpen: () => send('phone-open'), // Gerenciar Arquivos Celular (src-tauri/src/phone_window.rs)
      kvmOpen: () => send('kvm-open'), // Compartilhamento de Mouse (src-tauri/src/kvm_window.rs)
      // ChatGPT card (src-tauri/src/chatgpt.rs): writing / done events, its app to the front
      onChatgpt: on('chatgpt'),
      gptOpen: () => call('gpt-open'),
      codexCli: () => call('codex-cli'),
      codexTest: () => call('codex-test'),
      onShotDone: on('shot-done'),
      // Conversor MarkItDown in Ajustes (src-tauri/src/markitdown.rs): state, the .md folder, preparing it
      mdState: () => call('md-state'),
      mdFolder: (create) => call('md-folder', !!create),
      mdSetup: () => send('md-setup'),
      mdVenvInstall: () => call('md-venv-install'),
      onMdSetup: on('md-setup'),
      pickerList: () => call('picker-list'),
      pickerCopy: (text) => call('picker-copy', text),
      // the global shortcuts and changing them (src-tauri/src/shortcuts.rs): [{ id, accel, label, isDefault, ok, off, serviceId }]
      shortcuts: () => call('shortcuts'),
      onShortcuts: on('shortcuts'),
      setShortcut: (id, accel) => call('shortcut-set', id, accel),
      swapShortcut: (id, accel) => call('shortcut-swap', id, accel),
      resetShortcut: (id) => call('shortcut-reset', id || ''),
      pauseShortcuts: (on) => call('shortcuts-pause', !!on),
      // master enable/disable per service (src-tauri/src/services.rs)
      servicesState: () => call('services-state'),
      setService: (id, on) => call('service-set', id, !!on),
      onServices: on('services'),
      setInteractive: (v) => send('set-interactive', !!v),
      focus: (v) => send('focus', !!v),
      drag: (phase, dx, dy) => send('drag', phase, dx, dy),
      dragCall: (phase, dx, dy) => call('drag', phase, dx, dy),
      onEdge: on('edge'),
      onLook: on('look'),
      onSettings: on('settings'),
      media: (action, value) => send('media-cmd', action, value),
      permission: (id, decision) => send('permission', id, decision),
      onPermissionClosed: on('permission-closed'),
      answerQuestion: (id, answers) => send('question-answer', id, answers),
      openReply: (sid) => send('open-reply', sid),
      openReplyView: (turn) => send('open-reply-view', turn),
      openWhatsApp: (opts) => send('open-whatsapp', opts || {}),
      openMarkdown: () => send('md-open'), // the O tab: Conversor MarkItDown
      // the full menu's cards (full-menu.js): the same as Ctrl+Alt+C / T, M / B
      pickerToggle: () => send('picker-toggle'),
      ocrToggle: () => send('ocr-toggle'),
      ocrList: () => call('ocr-list'),
      devCmd: (c) => send('dev-cmd', c),
      onWaSuggestions: on('wa-suggestions'),
      onWaBridge: on('wa-bridge'),
      onWaContacts: on('wa-contacts'),
      onWaInbox: on('wa-inbox'),
      onReplyReady: on('reply-ready'),
      waAiTest: () => call('wa-ai-test'),
      setWaAi: (id) => send('set-wa-ai', id),
      openExternal: (url) => send('open-external', url),
      setSetting: (key, value) => send('set-setting', key, !!value),
      setQuickTabs: (tabs) => call('set-quick-tabs', tabs),
      setColor: (key, value) => send('set-color', key, value),
      setSize: (key, value) => send('set-size', key, value),
      setEyeTheme: (id) => send('set-eye-theme', id),
      panelHeight: (h) => call('panel-height', h),
      appCmd: (cmd) => send('app-cmd', cmd),
      platform: () => call('platform-info'),
      linuxOnbOpen: () => send('linux-onb-open'),
      linuxShortcutsGnome: () => call('linux-shortcuts-gnome'),
      onLinuxTheme: on('linux-theme'),
      onLinuxCompositor: on('linux-compositor'),
      onLinuxOnTopWarn: on('linux-ontop-warn'),
      onError: on('hawk-error'),
    };
    T.event.listen('linux-compositor', (e) => {
      const composited = !e.payload || e.payload.composited !== false;
      document.body.classList.toggle('no-compositor', !composited);
    });
    // Where the island is (CSS px in the window): Rust lets clicks through everywhere else and catches the
    // mouse only over it. Sent when it moves or resizes (expanding, docking, dragging).
    let last = '';
    const report = () => {
      const el = document.getElementById('island');
      if (!el) return;
      const base = el.getBoundingClientRect();
      const rects = [];
      let r = { left: base.left, top: base.top, right: base.right, bottom: base.bottom, width: base.width, height: base.height };
      if (base.width > 0 && base.height > 0) {
        rects.push({ x: base.left, y: base.top, w: base.width, h: base.height });
      }
      // Report every visible detached popup / side indicator / ambient mini / note pin individually so compact clock keeps empty sides click-through
      const floating = [
        ...el.querySelectorAll('.peek, .bt-peek, .timer-msg, .water, .update-notch, .notch-icon, .notch-mic, .notch-eq, .notch-timer'),
        document.getElementById('ambientMini'),
        document.getElementById('ambVol'),
        document.getElementById('notePins'),
      ];
      floating.forEach((m) => {
        if (!m || m.hidden || m.offsetParent === null && getComputedStyle(m).position !== 'fixed') return;
        const b = m.getBoundingClientRect();
        if (b.width <= 0 || b.height <= 0 || parseFloat(getComputedStyle(m).opacity) < 0.05) return;
        if (b.left >= r.left && b.top >= r.top && b.right <= r.right && b.bottom <= r.bottom && rects.length === 1) return;
        rects.push({ x: b.left, y: b.top, w: b.width, h: b.height });
        const left = Math.min(r.left, b.left), top = Math.min(r.top, b.top);
        const right = Math.max(r.right, b.right), bottom = Math.max(r.bottom, b.bottom);
        r = { left, top, width: right - left, height: bottom - top, right, bottom };
      });
      const key = rects.map((q) => `${Math.round(q.x)},${Math.round(q.y)},${Math.round(q.w)},${Math.round(q.h)}`).join('|');
      if (key === last) return;
      last = key;
      send('island-rect', { x: r.left, y: r.top, w: r.width, h: r.height, rects });
    };
    window.addEventListener('DOMContentLoaded', () => {
      const el = document.getElementById('island');
      if (el && window.ResizeObserver) new ResizeObserver(report).observe(el);
      if (el && window.MutationObserver) {
        new MutationObserver(report).observe(el, { attributes: true, attributeFilter: ['class', 'data-cc', 'data-claude'] });
        new MutationObserver(report).observe(document.body, { attributes: true, attributeFilter: ['class', 'data-edge'] });
      }
      report();
      setInterval(report, 150);
      // the page is ready for its first settings / edge / events
      send('ready');
    });
  }

  if (api === 'wa') {
    window.wa = {
      list: () => call('wa-list'),
      save: (c) => call('wa-save', c),
      remove: (id) => call('wa-delete', id),
      send: (target, text) => call('wa-send', target, text),
      close: () => send('wa-close'),
      inbox: () => call('wa-inbox'),
      onInbox: on('wa-inbox'),
      dismiss: (ids) => send('wa-dismiss', ids),
      setFav: (id, v) => call('wa-fav', id, v),
      target: (title) => call('wa-target', title),
      lastReceived: (t) => call('wa-last', t),
      media: (id) => call('wa-media', id),
      openLink: (url) => send('wa-open-link', url),
      directory: (fresh) => call('wa-directory', fresh === true),
      suggestions: () => call('wa-suggestions'),
      onSuggestions: on('wa-suggestions'),
      suggest: (t) => call('wa-suggest', t),
      styles: () => call('wa-styles'),
      rewrite: (t) => call('wa-rewrite', t),
      bridge: () => call('wa-bridge-state'),
      onBridge: on('wa-bridge'),
      launch: (restart) => call('wa-bridge-launch', restart),
      onReplyNewest: on('wa-reply-newest'),
      ...spelling,
    };
  }

  if (api === 'reply') {
    window.reply = {
      get: () => call('reply-get'),
      send: (text) => call('reply-send', text),
      close: () => send('reply-close'),
      onLoad: on('reply-load'),
      onState: on('reply-state'),
      ...spelling,
    };
  }

  if (api === 'buds') {
    // the Galaxy Buds window (src-tauri/src/buds.rs)
    window.buds = {
      state: () => call('buds-state'),
      onState: on('buds-state'),
      noise: (mode) => send('buds-noise', mode),
      eq: (preset) => send('buds-eq', preset),
      ambient: (on) => send('buds-ambient', !!on),
      close: () => send('buds-close'),
    };
  }

  if (api === 'shot') {
    // the Captura de Tela window (src-tauri/src/shot.rs): the capture, and the final image (a PNG data URL) out
    window.shot = {
      get: () => call('shot-get'),
      copy: (png) => call('shot-copy', png),
      save: (png) => call('shot-save', png),
      close: () => send('shot-close'),
      onNew: on('shot-new'),
    };
  }
  if (api === 'devkit') {
    // Kit Desenvolvedor (ui/devkit, src-tauri/src/devkit.rs)
    window.devkit = {
      copy: (text) => call('devkit-copy', String(text)).then((ok) => !!ok, () => false),
      close: () => send('devkit-close'),
      minimize: () => send('devkit-min'),
      toggleMax: () => call('devkit-max').then((on) => !!on, () => false), // Maximizar / Restaurar; true = maximized
    };
  }


  if (api === 'phone') {
    // Gerenciar Arquivos Celular (ui/phone, src-tauri/src/phone/*, phone_window.rs): the phone over Wi-Fi
    window.phone = {
      // pairing
      start: () => call('phone-start'),            // -> {ok, lastIp, port, connected}
      // the PC calls the phone (it is the server): the user types the IP shown in the app, the phone asks to allow
      connectIp: (ip, port) => call('phone-connect-ip', ip, port), // -> {ok} | {ok:false, error}
      cancelConnect: () => call('phone-cancel-connect'),
      disconnect: () => call('phone-disconnect'),
      stop: () => send('phone-stop'),
      onState: on('phone-state'),                  // {state:'connecting'|'connected'|'disconnected', device?, mode?, status?}
      pcNameGet: () => call('phone-pc-name-get'),  // "Nome deste PC" -> {name, defaultName}
      pcNameSet: (name) => call('phone-pc-name-set', name), // empty = Windows' name -> {ok, name}
      // commands to the phone: resolves with `data`, rejects with the error text
      request: (cmd, args) => call('phone-request', cmd, args || {}).then((r) => (r && r.ok ? r.data : Promise.reject(new Error((r && r.error) || 'Falha')))),
      url: (path, params) => call('phone-url', path, params || {}), // -> 'http://127.0.0.1:<port>/thumb?t=..&path=..'
      onProgress: on('phone-progress'),            // long scans: {job, done, total, label}
      onNet: on('phone-net'),                      // every 5 s: {latencyMs, phone:{band,freqMhz,linkMbps,rssi}, pc:{kind,band,linkMbps}, speedBps}
      // transfers
      download: (paths, mode) => call('phone-download', paths, mode || 'plain'), // to Downloads; mode 'plain' | 'zip' -> {ids:[...]}
      downloadApk: (pkg, suggestedName) => call('phone-download-apk', pkg, suggestedName), // an installed app's .apk / .apks
      saveApp: () => call('phone-save-app'),       // Hawk Arquivos APK -> Downloads: {ok, path} | {ok:false, error}
      uploadPick: (destDir) => call('phone-upload-pick', destDir),   // Windows' open dialog (multi) -> {ids:[...]} | {cancel:true}
      uploadPaths: (paths, destDir) => call('phone-upload', paths, destDir),
      cancel: (id) => send('phone-cancel', id),
      onTransfer: on('phone-transfer'),            // {id, dir:'down'|'up', name, done, total, speed, state, path?, error?}
      reveal: (path) => send('phone-reveal', path),// opens Explorer with the file selected
      dragOut: (paths) => call('phone-drag-out', paths), // -> {ok} | {ok:false, error}
      onDrop: on('phone-drop'),                    // [paths] dropped on the window (Windows -> phone)
      onDragOver: on('phone-drag-over'),           // {over:bool}
      firewall: () => call('phone-firewall'),
      allowFirewall: () => call('phone-firewall-allow'),
      openFirewallSettings: () => call('phone-firewall-open'),
      // the window
      close: () => send('phone-close'),
      minimize: () => send('phone-min'),
      toggleMax: () => call('phone-max').then((on) => !!on, () => false),
    };
  }
  if (api === 'kvm') {
    // Compartilhamento de Mouse (ui/kvm, src-tauri/src/kvm/*, kvm_window.rs): mouse, keyboard, and screen over the LAN
    window.kvm = {
      // state & settings
      state: () => call('kvm-state'),
      setHidden: (on) => call('kvm-set-hidden', !!on),
      setName: (name) => call('kvm-set-name', name || ''),
      setClipboard: (on) => call('kvm-set-clipboard', !!on), // "Área de transferência compartilhada"
      setScreenShare: (on) => call('kvm-set-screen-share', !!on),
      setCompatMode: (on) => call('kvm-set-compat-mode', !!on),
      removeCompatRules: () => call('kvm-remove-compat-rules'),
      syncClipboard: () => call('kvm-sync-clipboard'),
      allowFirewall: () => call('kvm-firewall'), // UAC prompt to create the TCP 53341-53345 rule
      openFirewallSettings: () => call('kvm-firewall-open-settings'),
      onState: on('kvm-state'),
      onOwnerPause: on('kvm-owner-pause'),
      // pairing by IP
      pairRequest: (ip, porta, nome) => call('kvm-pair-request', ip || '', Number(porta) || 53341, nome || ''),
      pairAnswer: (reqId, modo) => call('kvm-pair-answer', reqId || '', modo || 'reject'),
      pairCancel: () => call('kvm-pair-cancel'),
      unpair: (pcId) => call('kvm-unpair', pcId),
      onPairIncoming: on('kvm-pair-incoming'),
      onPairResult: on('kvm-pair-result'),
      // connection, probe & reconnect
      connect: (pcId) => call('kvm-connect', pcId),
      reconnectCancel: (pcId) => call('kvm-reconnect-cancel', pcId || ''),
      probe: () => call('kvm-probe'),
      setPeerIp: (pcId, ip, porta) => call('kvm-set-peer-ip', pcId, ip || '', Number(porta) || 53341),
      disconnect: () => call('kvm-disconnect'),
      onConnectResult: on('kvm-connect-result'),
      onControl: on('kvm-control'),
      // files between the PCs (copy / paste, drag): {id, name, size, done, dir:'in'|'out', state}
      cancelTransfer: (id) => call('kvm-cancel-transfer', id),
      clearTransfers: () => call('kvm-clear-transfers'),
      onTransfer: on('kvm-transfer'),
      onClip: on('kvm-clip'), // {kind:'text'|'files', count, from}
      // monitors & edge
      monitors: () => call('kvm-monitors'),
      setEdge: (monitorId, side) => call('kvm-set-edge', monitorId, side),
      // screen viewing & remote control
      screenOpen: (pcId) => call('kvm-screen-open', pcId),
      screenClose: () => send('kvm-screen-close'),
      screenSelect: (monitorId) => call('kvm-screen-select', monitorId),
      screenAck: (seq) => send('kvm-screen-ack', seq),
      screenControl: (on) => send('kvm-screen-control', !!on),
      screenInput: (obj) => send('kvm-screen-input', obj),
      screenAnswer: (accept, dontAsk) => call('kvm-screen-answer', !!accept, !!dontAsk),
      screenReady: (codecs, profiles) => call('kvm-screen-ready', codecs, profiles),
      screenKeyframe: () => send('kvm-screen-keyframe'),
      screenStop: () => call('kvm-screen-stop'),
      screenForget: (pcId) => call('kvm-screen-forget', pcId),
      screenMinimize: () => send('kvm-screen-min'),
      screenToggleMax: () => call('kvm-screen-max').then((on) => !!on, () => false),
      onScreenFrame: on('kvm-screen-frame'),
      onScreenStatus: on('kvm-screen-status'),
      onScreenRequest: on('kvm-screen-request'),
      onViewingMode: on('kvm-viewing-mode'),
      // main settings window
      open: () => send('kvm-open'),
      close: () => send('kvm-close'),
      minimize: () => send('kvm-min'),
      toggleMax: () => call('kvm-max').then((on) => !!on, () => false),
    };
  }

  if (api === 'ocrtext') {
    // the full text of one the Coletor de texto read (src-tauri/src/ocr.rs)
    window.ocrText = {
      text: () => call('ocr-view-text'),
      copy: () => call('ocr-view-copy'),
      close: () => send('ocr-view-close'),
      onText: on('ocr-view'),
    };
  }

  if (api === 'notes') {
    // the notes' windows (src-tauri/src/notes.rs): new.html, note.html, pick.html
    window.notes = {
      state: () => call('notes-state'),
      onNotes: on('notes'),
      closeNew: () => send('notes-new-close'),
      create: (kind, text, items) => call('notes-create', kind, text, items),
      get: (id) => call('note-get', id),
      update: (id, items) => send('note-update', id, items),
      size: (id, w, h, open) => call('note-size', id, w, h, open), // -> the height it gets (its saved one or the default, as the screen allows)
      edge: (id) => send('note-edge', id), // a press on the bottom edge: Rust follows the cursor until the button is let go (then saves)
      edgeW: (id) => send('note-edge-w', id), // a press on the left edge: Rust follows the cursor for width
      edgeBoth: (id) => send('note-edge-both', id), // a press on the bottom-left corner: Rust follows both width and height
      edgeStep: (id, mode, wantW, wantH, phase) => call('note-edge-step', id, mode, wantW, wantH, phase),
      platform: () => call('platform-info'),
      openLink: (url) => send('note-open-link', url), // opens validated http(s) URL in browser
      edit: (id, text, items) => call('note-edit', id, text, items),
      pin: (id) => send('note-pin', id),
      unpin: (ids) => send('notes-unpin', ids),
      remove: (id) => send('note-delete', id),
      drag: (id, phase, dx, dy) => send('note-drag', id, phase, dx, dy),
      closePick: () => send('notes-pick-close'),
    };
  }
  if (api === 'md') {
    // the Conversor MarkItDown window (src-tauri/src/markitdown.rs)
    window.md = {
      state: () => call('md-state'),
      pick: () => call('md-pick'),
      convert: (src) => call('md-convert', src),
      reveal: (path) => send('md-reveal', path),
      close: () => send('md-close'),
      onProgress: on('md-progress'),
      onDone: on('md-done'),
      onSetup: on('md-setup'),
      installFfmpeg: () => send('md-ffmpeg'),
      cancelFfmpeg: () => send('md-ff-cancel'),
      removeFfmpeg: () => call('md-ff-remove'),
      fit: (h) => send('md-fit', h),
      onFfmpeg: on('md-ffmpeg'),
      setAiKey: (key) => call('md-ai-set', key),
      onFile: on('md-file'), // a file handed over by the Conversão de arquivos (convert.js)
      clearAiKey: () => call('md-ai-clear'),
    };
  }
  if (api === 'onboarding-linux') {
    window.linuxOnboarding = {
      platformInfo: () => call('platform-info'),
      verify: () => call('linux-onb-verify'),
      confirmVisual: (v) => call('linux-onb-user-confirm', !!v),
      minimize: () => send('linux-onb-min'),
      close: () => send('linux-onb-close'),
      gnomeInstall: () => call('linux-onb-gnome-install'),
      gnomeLogout: () => call('linux-onb-gnome-logout'),
      gnomeExtApp: () => call('linux-onb-gnome-ext-app'),
      gnomeAppIndicator: () => call('linux-onb-gnome-appindicator'),
      gnomeXwayland: (useExt) => call('linux-onb-gnome-xwayland', !!useExt),
      gnomeShortcuts: () => call('linux-onb-gnome-shortcuts'),
      udevInstall: () => call('linux-onb-udev-install'),
      kdeRule: () => call('linux-onb-kde-rule'),
      kdeOpen: () => call('linux-onb-kde-open'),
      x11Wm: () => call('linux-onb-x11-wm'),
    };
  }
})();
